// SPDX-License-Identifier: GPL-3.0-or-later
//! WebView2 download integration. wry only reports download start/finish, so
//! we subscribe to `DownloadStarting` on the underlying `ICoreWebView2` to get
//! the download operation: progress, pause/resume and cancel, and to suppress
//! WebView2's own download flyout.
//!
//! All callbacks run on the UI thread, so live operations are kept in a
//! thread-local registry keyed by our download id.

use crate::app::UserEvent;
use crate::window::TabId;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED, COREWEBVIEW2_DOWNLOAD_STATE,
    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
    ICoreWebView2_4, ICoreWebView2DownloadOperation,
};
use webview2_com::{
    BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
    take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR};
use wry::WebViewExtWindows;

/// Events reported to the app. `id` is the operation id (not the download-list id).
#[derive(Debug)]
pub enum DownloadEvent {
    /// A download started. `path` is where it will be saved.
    Started {
        tab: TabId,
        id: u64,
        url: String,
        path: PathBuf,
        total: Option<u64>,
    },
    Progress {
        id: u64,
        received: u64,
        total: Option<u64>,
    },
    /// Paused (by the user or the page) or resumed.
    Paused { id: u64, paused: bool },
    /// Terminal state.
    Finished {
        id: u64,
        completed: bool,
        cancelled: bool,
        path: Option<PathBuf>,
        reason: Option<String>,
    },
}

thread_local! {
    static OPS: RefCell<HashMap<u64, ICoreWebView2DownloadOperation>> = RefCell::new(HashMap::new());
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
    static SAVE_AS: RefCell<crate::save_page::PendingSaves<TabId>> = RefCell::new(Default::default());
}

fn total_of(op: &ICoreWebView2DownloadOperation) -> Option<u64> {
    let mut total = 0i64;
    unsafe { op.TotalBytesToReceive(&raw mut total).ok()? };
    (total > 0).then_some(total as u64)
}

fn received_of(op: &ICoreWebView2DownloadOperation) -> u64 {
    let mut r = 0i64;
    unsafe {
        let _ = op.BytesReceived(&raw mut r);
    }
    r.max(0) as u64
}

fn reason_text(r: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON) -> String {
    match r.0 {
        1 => "Failed".into(),
        2 => "Access denied".into(),
        3 => "Disk full".into(),
        4 => "File name too long".into(),
        5 => "File too large".into(),
        6 => "Blocked (virus)".into(),
        7 => "Temporary file error".into(),
        8 => "Blocked by policy".into(),
        9 => "Security check failed".into(),
        10 => "File was truncated".into(),
        11 => "File already changed".into(),
        12..=16 => "Network error".into(),
        17..=25 => "Server error".into(),
        26 => "Cancelled".into(),
        27 => "Browser closed".into(),
        29 => "Download process crashed".into(),
        _ => format!("Interrupted ({})", r.0),
    }
}

/// Attach the download handler to a content webview.
/// `choose_path` maps WebView2's suggested path to the final path.
/// A Save As dialog opened in `tab`: the next download it starts keeps the chosen path.
pub fn expect_save_as(tab: TabId) {
    SAVE_AS.with(|s| s.borrow_mut().mark(tab, Instant::now()));
}

/// The Save As dialog in `tab` was cancelled.
pub fn cancel_save_as(tab: TabId) {
    SAVE_AS.with(|s| s.borrow_mut().clear(&tab));
}

pub fn attach(
    webview: &wry::WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
    choose_path: impl Fn(PathBuf) -> PathBuf + 'static,
) -> windows::core::Result<()> {
    let core = webview.webview();
    let core4: ICoreWebView2_4 = core.cast()?;
    let mut token = 0i64;
    let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        unsafe {
            let op = args.DownloadOperation()?;
            let mut uri = PWSTR::null();
            op.Uri(&raw mut uri)?;
            let url = take_pwstr(uri);
            let mut suggested = PWSTR::null();
            args.ResultFilePath(&raw mut suggested)?;
            let suggested = PathBuf::from(take_pwstr(suggested));
            // Save As: the user already picked the path in the dialog.
            let path = if SAVE_AS.with(|s| s.borrow_mut().take(&tab, Instant::now())) {
                suggested
            } else {
                let path = choose_path(suggested);
                args.SetResultFilePath(&HSTRING::from(path.as_os_str()))?;
                path
            };
            // Suppress the built-in download flyout; we show our own UI.
            args.SetHandled(true)?;

            let id = NEXT_ID.with(|n| {
                let id = n.get();
                n.set(id + 1);
                id
            });
            OPS.with(|o| o.borrow_mut().insert(id, op.clone()));
            let _ = proxy.send_event(UserEvent::Download(DownloadEvent::Started {
                tab,
                id,
                url,
                path,
                total: total_of(&op),
            }));

            // Progress, throttled to ~4 updates per second.
            let p = proxy.clone();
            let last = Cell::new(Instant::now().checked_sub(Duration::from_secs(1)).unwrap());
            let mut t1 = 0i64;
            op.add_BytesReceivedChanged(
                &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                    if let Some(op) = op
                        && last.get().elapsed() >= Duration::from_millis(250)
                    {
                        last.set(Instant::now());
                        let _ = p.send_event(UserEvent::Download(DownloadEvent::Progress {
                            id,
                            received: received_of(&op),
                            total: total_of(&op),
                        }));
                    }
                    Ok(())
                })),
                &raw mut t1,
            )?;

            let p = proxy.clone();
            let mut t2 = 0i64;
            op.add_StateChanged(
                &StateChangedEventHandler::create(Box::new(move |op, _| {
                    let Some(op) = op else {
                        return Ok(());
                    };
                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                    op.State(&raw mut state)?;
                    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                    let _ = op.InterruptReason(&raw mut reason);
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
                        || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED
                    {
                        let paused = state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                        let _ =
                            p.send_event(UserEvent::Download(DownloadEvent::Paused { id, paused }));
                        return Ok(());
                    }
                    let completed = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                    let mut path = PWSTR::null();
                    let path = op
                        .ResultFilePath(&raw mut path)
                        .ok()
                        .map(|()| PathBuf::from(take_pwstr(path)));
                    let cancelled = reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED;
                    OPS.with(|o| o.borrow_mut().remove(&id));
                    let _ = p.send_event(UserEvent::Download(DownloadEvent::Finished {
                        id,
                        completed,
                        cancelled,
                        path,
                        reason: (!completed && !cancelled).then(|| reason_text(reason)),
                    }));
                    Ok(())
                })),
                &raw mut t2,
            )?;
        }
        Ok(())
    }));
    unsafe { core4.add_DownloadStarting(&handler, &raw mut token) }
}

fn with_op(id: u64, f: impl FnOnce(&ICoreWebView2DownloadOperation)) -> bool {
    OPS.with(|o| match o.borrow().get(&id) {
        Some(op) => {
            f(op);
            true
        }
        None => false,
    })
}

pub fn cancel(id: u64) -> bool {
    with_op(id, |op| unsafe {
        let _ = op.Cancel();
    })
}

pub fn pause(id: u64) -> bool {
    with_op(id, |op| unsafe {
        let _ = op.Pause();
    })
}

pub fn resume(id: u64) -> bool {
    with_op(id, |op| unsafe {
        let _ = op.Resume();
    })
}
