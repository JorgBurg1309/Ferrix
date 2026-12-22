// SPDX-License-Identifier: GPL-3.0-or-later
//! Direct WebView2 API access for things wry does not expose
//! (through the `webview2-com` bindings).

// The functions here import the WebView2 COM bindings (hundreds of interfaces, handlers and
// constants) with a glob, as the bindings are used.
#![allow(clippy::wildcard_imports)]

use crate::app::UserEvent;
use crate::window::TabId;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_8, ICoreWebView2Settings2};
use webview2_com::{
    IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler, take_pwstr,
};
use windows::core::{BOOL, Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub const APP_NAME: &str = "Ferrix";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The engine's default user agent of a webview.
pub fn default_user_agent(webview: &WebView) -> Option<String> {
    unsafe {
        let settings = webview.webview().Settings().ok()?;
        let s2: ICoreWebView2Settings2 = settings.cast().ok()?;
        let mut ua = PWSTR::null();
        s2.UserAgent(&raw mut ua).ok()?;
        Some(take_pwstr(ua))
    }
}

/// Mute or unmute a webview's audio.
pub fn set_muted(webview: &WebView, muted: bool) {
    unsafe {
        if let Ok(w8) = webview.webview().cast::<ICoreWebView2_8>() {
            let _ = w8.SetIsMuted(muted);
        }
    }
}

/// (playing audio, muted) of a webview.
fn audio_state(w8: &ICoreWebView2_8) -> (bool, bool) {
    let (mut playing, mut muted) = (BOOL(0), BOOL(0));
    unsafe {
        let _ = w8.IsDocumentPlayingAudio(&raw mut playing);
        let _ = w8.IsMuted(&raw mut muted);
    }
    (playing.as_bool(), muted.as_bool())
}

/// Report audio changes (sound playing / muted) of a tab as `UserEvent::Audio`.
pub fn attach_audio(
    webview: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    let w8: ICoreWebView2_8 = webview.webview().cast()?;
    let report = move |w8: &ICoreWebView2_8, proxy: &EventLoopProxy<UserEvent>| {
        let (playing, muted) = audio_state(w8);
        let _ = proxy.send_event(UserEvent::Audio {
            tab,
            playing,
            muted,
        });
    };
    let (p1, p2) = (proxy.clone(), proxy);
    let (r1, r2) = (report, report);
    let mut token = 0i64;
    unsafe {
        w8.add_IsDocumentPlayingAudioChanged(
            &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(w8) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                    r1(&w8, &p1);
                }
                Ok(())
            })),
            &raw mut token,
        )?;
        w8.add_IsMutedChanged(
            &IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(w8) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                    r2(&w8, &p2);
                }
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

/// Capture what a webview shows (its visible viewport) as a JPEG (`png = false`) or PNG.
/// `done` runs on the UI thread with the image bytes, or `None` when the capture failed.
pub fn capture_preview(webview: &WebView, png: bool, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    };
    use windows::Win32::System::Com::STREAM_SEEK_SET;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
        done(None);
        return;
    };
    let format = if png {
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG
    } else {
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG
    };
    // `done` is called exactly once: by the handler, or here when the call itself fails.
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let in_handler = done.clone();
    let reader = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        let bytes = hr.is_ok().then(|| read_stream(&reader)).flatten();
        if let Some(f) = in_handler.borrow_mut().take() {
            f(bytes);
        }
        Ok(())
    }));
    let started = unsafe { webview.webview().CapturePreview(format, &stream, &handler) };
    if started.is_err()
        && let Some(f) = done.borrow_mut().take()
    {
        f(None);
    }

    fn read_stream(s: &windows::Win32::System::Com::IStream) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        unsafe {
            s.Seek(0, STREAM_SEEK_SET, None).ok()?;
            loop {
                let mut n = 0u32;
                let _ = s.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&raw mut n));
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n as usize]);
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

/// Standard base64 (with padding), for `data:` URLs.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Replace the engine vendor's brand token (`Edg/<version>`) with ours.
/// The `Chrome/` and `Safari/` tokens are kept: they describe the rendering engine and
/// many sites need them to serve a working page.
pub fn branded_user_agent(default: &str) -> String {
    let ours = format!("{APP_NAME}/{APP_VERSION}");
    let mut parts: Vec<String> = default
        .split(' ')
        .filter(|p| !p.is_empty())
        .map(|p| {
            if p.starts_with("Edg/") || p.starts_with("EdgA/") || p.starts_with("Edge/") {
                ours.clone()
            } else {
                p.to_string()
            }
        })
        .collect();
    if !parts.contains(&ours) {
        parts.push(ours);
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn clear_kinds_keep_passwords_unless_asked() {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        let k = super::clear_kinds(true, false, false).0;
        assert_ne!(k & COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0, 0);
        assert_ne!(k & COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0, 0);
        assert_eq!(k & COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE.0, 0);
        assert_eq!(k & COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL.0, 0);
        assert_eq!(k & COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0, 0);
        let p = super::clear_kinds(false, true, false).0;
        assert_eq!(p, COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE.0);
        let a = super::clear_kinds(false, false, true).0;
        assert_eq!(a, COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL.0);
        assert_eq!(super::clear_kinds(false, false, false).0, 0);
    }

    use super::*;

    #[test]
    fn base64_matches_the_rfc_vectors() {
        let cases = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (i, o) in cases {
            assert_eq!(base64(i.as_bytes()), o);
        }
        assert_eq!(base64(&[0xff, 0xfe]), "//4=");
    }

    #[test]
    fn brands_user_agent() {
        let d = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
        let b = branded_user_agent(d);
        assert!(b.ends_with(&format!("Safari/537.36 Ferrix/{APP_VERSION}")));
        assert!(!b.contains("Edg"));
        // no vendor token: appended once
        let b2 = branded_user_agent("Mozilla/5.0 X");
        assert_eq!(b2, format!("Mozilla/5.0 X Ferrix/{APP_VERSION}"));
        assert_eq!(branded_user_agent(&b2), b2);
    }
}

thread_local! {
    /// Right-clicks waiting for the Ferrix menu: the event args (to pick an engine command)
    /// and the deferral that keeps them alive.
    static PENDING_MENUS: std::cell::RefCell<
        std::collections::HashMap<
            TabId,
            (
                webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ContextMenuRequestedEventArgs,
                webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Deferral,
            ),
        >,
    > = Default::default();
}

/// Show Ferrix's own menu for right-clicks in a page: the click is reported as
/// `UserEvent::PageMenu`; finish it with `finish_page_menu`.
pub fn attach_context_menu(
    webview: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    use webview2_com::ContextMenuRequestedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_11;
    let w11: ICoreWebView2_11 = webview.webview().cast()?;
    let mut token = 0i64;
    unsafe {
        w11.add_ContextMenuRequested(
            &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let req = read_menu_request(tab, &args)?;
                args.SetHandled(true)?;
                let deferral = args.GetDeferral()?;
                let old = PENDING_MENUS.with(|p| p.borrow_mut().insert(tab, (args, deferral)));
                if let Some((_, d)) = old {
                    let _ = d.Complete();
                }
                let _ = proxy.send_event(UserEvent::PageMenu(req));
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

/// Done with a right-click: run the engine's command `command` (from the request's
/// native items), or nothing.
pub fn finish_page_menu(tab: TabId, command: Option<i32>) {
    if let Some((args, deferral)) = PENDING_MENUS.with(|p| p.borrow_mut().remove(&tab)) {
        unsafe {
            if let Some(id) = command {
                let _ = args.SetSelectedCommandId(id);
            }
            let _ = deferral.Complete();
        }
    }
}

fn read_menu_request(
    tab: TabId,
    args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ContextMenuRequestedEventArgs,
) -> windows::core::Result<crate::page_menu::Request> {
    use crate::page_menu::{NativeItem, Request, Target};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    unsafe {
        let t = args.ContextMenuTarget()?;
        let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND::default();
        t.Kind(&raw mut kind)?;
        let target = match kind {
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE => Target::Image,
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_SELECTED_TEXT => Target::SelectedText,
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_AUDIO => Target::Audio,
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_VIDEO => Target::Video,
            _ => Target::Page,
        };
        let flag = |f: &dyn Fn(*mut BOOL) -> windows::core::Result<()>| {
            let mut b = BOOL::default();
            f(&raw mut b).is_ok_and(|()| b.as_bool())
        };
        let text = |f: &dyn Fn(*mut PWSTR) -> windows::core::Result<()>| {
            let mut s = PWSTR::null();
            f(&raw mut s).ok().map(|()| take_pwstr(s))
        };
        let editable = flag(&|b| t.IsEditable(b));
        let link = flag(&|b| t.HasLinkUri(b))
            .then(|| text(&|s| t.LinkUri(s)))
            .flatten();
        // HasSourceUri reads false for images in some runtimes: ask for the address anyway.
        let source = text(&|s| t.SourceUri(s)).filter(|s| !s.is_empty());
        let selection = flag(&|b| t.HasSelection(b))
            .then(|| text(&|s| t.SelectionText(s)))
            .flatten();
        let mut at = windows::Win32::Foundation::POINT::default();
        args.Location(&raw mut at)?;
        let items = args.MenuItems()?;
        let mut count = 0u32;
        items.Count(&raw mut count)?;
        let mut native = Vec::new();
        for i in 0..count {
            let item = items.GetValueAtIndex(i)?;
            let mut k = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default();
            item.Kind(&raw mut k)?;
            let mut id = 0;
            item.CommandId(&raw mut id)?;
            native.push(NativeItem {
                name: text(&|s| item.Name(s)).unwrap_or_default(),
                label: text(&|s| item.Label(s)).unwrap_or_default(),
                id,
                enabled: flag(&|b| item.IsEnabled(b)),
                separator: k == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
                checked: k == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX
                    && flag(&|b| item.IsChecked(b)),
            });
        }
        Ok(Request {
            tab,
            x: at.x,
            y: at.y,
            target,
            editable,
            link,
            source,
            selection,
            native,
        })
    }
}

/// Reload the page and everything on it from the network (Ctrl+Shift+R).
pub fn reload_ignoring_cache(webview: &WebView) {
    cdp(webview, "Page.reload", r#"{"ignoreCache":true}"#);
}

/// Run a DevTools protocol method and get its JSON answer (None when it failed).
fn cdp_call(
    core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    method: &str,
    params: &str,
    done: impl FnOnce(Option<String>) + 'static,
) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    let method = windows::core::HSTRING::from(method);
    let params = windows::core::HSTRING::from(params);
    // `done` is called exactly once: by the handler, or here when the call itself fails.
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let in_handler = done.clone();
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, json| {
        if let Some(f) = in_handler.borrow_mut().take() {
            f(hr.is_ok().then_some(json));
        }
        Ok(())
    }));
    let started = unsafe { core.CallDevToolsProtocolMethod(&method, &params, &handler) };
    if started.is_err()
        && let Some(f) = done.borrow_mut().take()
    {
        f(None);
    }
}

/// Capture the page as PNG: the visible part, or the whole page.
pub fn capture_page(
    webview: &WebView,
    area: crate::screenshot::Area,
    done: impl FnOnce(Option<Vec<u8>>) + 'static,
) {
    use crate::screenshot::{Area, decode_capture, full_params, visible_params};
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
    fn shoot(core: &ICoreWebView2, params: String, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        cdp_call(core, "Page.captureScreenshot", &params, move |answer| {
            done(answer.as_deref().and_then(decode_capture));
        });
    }
    let core = webview.webview();
    match area {
        Area::Visible => shoot(&core, visible_params(), Box::new(done)),
        Area::Full => {
            let c = core.clone();
            cdp_call(&core, "Page.getLayoutMetrics", "{}", move |m| {
                match m.as_deref().and_then(full_params) {
                    Some(params) => shoot(&c, params, Box::new(done)),
                    None => done(None),
                }
            });
        }
    }
}

/// Run a DevTools protocol method on a webview (tests use it for real mouse input).
pub fn cdp(webview: &WebView, method: &str, params: &str) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    let w = webview.webview();
    let method = windows::core::HSTRING::from(method);
    let params = windows::core::HSTRING::from(params);
    unsafe {
        let _ = w.CallDevToolsProtocolMethod(
            &method,
            &params,
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
        );
    }
}

/// Run every request of a tab's pages past the ad and tracker blocker; blocked requests
/// get an empty 403 answer.
pub fn attach_blocker(
    webview: &WebView,
    tab: TabId,
    private: bool,
    blocker: crate::blocker::SharedBlocker,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::WebResourceRequestedEventHandler;
    let core = webview.webview();
    let all = windows::core::HSTRING::from("*");
    unsafe {
        // Also requests of iframes and workers where the runtime can tell us about them.
        match core.cast::<ICoreWebView2_22>() {
            Ok(w22) => w22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                &all,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => {
                core.AddWebResourceRequestedFilter(&all, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            }
        }
        let env = core.cast::<ICoreWebView2_2>()?.Environment()?;
        let mut token = 0i64;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&raw mut ctx)?;
                let request = args.Request()?;
                let mut uri = PWSTR::null();
                request.Uri(&raw mut uri)?;
                let uri = take_pwstr(uri);
                if blocker.privacy_signals(private) && crate::privacy_signals::applies_to(&uri) {
                    let headers = request.Headers()?;
                    for (name, value) in crate::privacy_signals::HEADERS {
                        headers.SetHeader(
                            &windows::core::HSTRING::from(name),
                            &windows::core::HSTRING::from(value),
                        )?;
                    }
                }
                if blocker.should_block(private, tab, &uri, crate::blocker::request_type(ctx.0)) {
                    let response = env.CreateWebResourceResponse(
                        None,
                        403,
                        &windows::core::HSTRING::from("Blocked by Ferrix"),
                        &windows::core::HSTRING::new(),
                    )?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

/// Add a script that runs before the scripts of every later document in the tab.
pub fn add_document_script(webview: &WebView, js: &str) {
    use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
    unsafe {
        let _ = webview.webview().AddScriptToExecuteOnDocumentCreated(
            &windows::core::HSTRING::from(js),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(()))),
        );
    }
}

/// A page's request for a new window (`window.open`, a `target=_blank` link), held open
/// until Ferrix has decided: dropping it answers "no window here"; `open_in` gives the page
/// the new tab's webview, so the pop-up keeps `window.opener` (sign-in pop-ups post back).
pub struct NewWindow {
    pub user: bool,
    args: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2NewWindowRequestedEventArgs,
    deferral: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Deferral,
}

impl NewWindow {
    /// Open the pop-up in `webview`, which must not have navigated yet.
    pub fn open_in(self, webview: &WebView) {
        let _ = unsafe { self.args.SetNewWindow(&webview.webview()) };
    }
}

impl Drop for NewWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = self.args.SetHandled(true);
            let _ = self.deferral.Complete();
        }
    }
}

thread_local! {
    /// New-window requests waiting for `UserEvent::NewWindowRequest`, by tab and address.
    static NEW_WINDOWS: std::cell::RefCell<std::collections::HashMap<(TabId, String), NewWindow>> =
        Default::default();
}

/// Hold a tab's new-window requests (wry only gives the address) until `take_new_window`.
pub fn attach_new_window_gesture(webview: &WebView, tab: TabId) -> windows::core::Result<()> {
    use webview2_com::NewWindowRequestedEventHandler;
    let core = webview.webview();
    let mut token = 0i64;
    unsafe {
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri = PWSTR::null();
                args.Uri(&raw mut uri)?;
                let mut user = BOOL::default();
                args.IsUserInitiated(&raw mut user)?;
                let deferral = args.GetDeferral()?;
                let request = NewWindow {
                    user: user.as_bool(),
                    args,
                    deferral,
                };
                NEW_WINDOWS.with(|m| m.borrow_mut().insert((tab, take_pwstr(uri)), request));
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

/// The waiting new-window request of `tab` for `url`, if any.
pub fn take_new_window(tab: TabId, url: &str) -> Option<NewWindow> {
    NEW_WINDOWS.with(|m| m.borrow_mut().remove(&(tab, url.to_string())))
}

/// Report a page's `window.close()` (allowed for windows a script opened) as `UserEvent::CloseRequest`.
pub fn attach_close_request(
    webview: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        webview.webview().add_WindowCloseRequested(
            &webview2_com::WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = proxy.send_event(UserEvent::CloseRequest { tab });
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

/// Report a page going into or out of fullscreen (a video's button) as `UserEvent::PageFullscreen`.
pub fn attach_fullscreen(
    webview: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        webview.webview().add_ContainsFullScreenElementChanged(
            &webview2_com::ContainsFullScreenElementChangedEventHandler::create(Box::new(
                move |wv, _| {
                    let mut on = windows::core::BOOL::default();
                    if let Some(wv) = wv {
                        wv.ContainsFullScreenElement(&raw mut on)?;
                    }
                    let on = on.as_bool();
                    let _ = proxy.send_event(UserEvent::PageFullscreen { tab, on });
                    Ok(())
                },
            )),
            &raw mut token,
        )?;
    }
    Ok(())
}

thread_local! {
    /// Permission requests waiting for the user's (or the stored) decision, by request id.
    static PENDING_PERMISSIONS: std::cell::RefCell<
        std::collections::HashMap<
            u64,
            (
                webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2PermissionRequestedEventArgs,
                webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Deferral,
            ),
        >,
    > = Default::default();
    static NEXT_PERMISSION_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

/// Ferrix decides site permissions (not WebView2's own store): every request is reported
/// as `UserEvent::PermissionRequest` and answered with `finish_permission`.
pub fn attach_permissions(
    webview: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::PermissionRequestedEventHandler;
    let core = webview.webview();
    let mut token = 0i64;
    unsafe {
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                if let Ok(a3) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                    let _ = a3.SetSavesInProfile(false);
                }
                let mut uri = PWSTR::null();
                args.Uri(&raw mut uri)?;
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&raw mut kind)?;
                let deferral = args.GetDeferral()?;
                let id = NEXT_PERMISSION_ID.with(|n| {
                    let id = n.get();
                    n.set(id + 1);
                    id
                });
                PENDING_PERMISSIONS.with(|p| p.borrow_mut().insert(id, (args, deferral)));
                let _ = proxy.send_event(UserEvent::PermissionRequest {
                    tab,
                    id,
                    url: take_pwstr(uri),
                    kind: kind.0,
                });
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

/// Answer a permission request: allow, or deny (`false`).
pub fn finish_permission(id: u64, allow: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    if let Some((args, deferral)) = PENDING_PERMISSIONS.with(|p| p.borrow_mut().remove(&id)) {
        unsafe {
            let _ = args.SetState(if allow {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            });
            let _ = deferral.Complete();
        }
    }
}

/// The domains of all cookies of the webview's profile (one entry per cookie).
pub fn list_cookie_domains(webview: &WebView, done: impl FnOnce(Vec<String>) + 'static) {
    use webview2_com::GetCookiesCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    let manager = webview
        .webview()
        .cast::<ICoreWebView2_2>()
        .and_then(|w| unsafe { w.CookieManager() });
    let Ok(manager) = manager else {
        done(Vec::new());
        return;
    };
    let done = std::cell::RefCell::new(Some(done));
    let r = unsafe {
        manager.GetCookies(
            &windows::core::HSTRING::new(),
            &GetCookiesCompletedHandler::create(Box::new(move |_, list| {
                let mut out = Vec::new();
                if let Some(list) = list {
                    let mut n = 0u32;
                    let _ = list.Count(&raw mut n);
                    for i in 0..n {
                        if let Ok(c) = list.GetValueAtIndex(i) {
                            let mut d = PWSTR::null();
                            if c.Domain(&raw mut d).is_ok() {
                                out.push(take_pwstr(d));
                            }
                        }
                    }
                }
                if let Some(f) = done.borrow_mut().take() {
                    f(out);
                }
                Ok(())
            })),
        )
    };
    if let Err(e) = r {
        eprintln!("[cookies] list failed: {e}");
    }
}

/// Delete a site's cookies (and its subdomains') and the storage of its origins.
pub fn delete_site_data(webview: &WebView, site: &str, visited: &[&str]) {
    use webview2_com::GetCookiesCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    for origin in crate::site_data::origins(site, visited) {
        let p = serde_json::json!({"origin": origin, "storageTypes": "all"});
        cdp(webview, "Storage.clearDataForOrigin", &p.to_string());
    }
    let Ok(manager) = webview
        .webview()
        .cast::<ICoreWebView2_2>()
        .and_then(|w| unsafe { w.CookieManager() })
    else {
        return;
    };
    let site = site.to_string();
    let m2 = manager.clone();
    unsafe {
        let _ = manager.GetCookies(
            &windows::core::HSTRING::new(),
            &GetCookiesCompletedHandler::create(Box::new(move |_, list| {
                if let Some(list) = list {
                    let mut n = 0u32;
                    let _ = list.Count(&raw mut n);
                    for i in 0..n {
                        let Ok(c) = list.GetValueAtIndex(i) else {
                            continue;
                        };
                        let mut d = PWSTR::null();
                        if c.Domain(&raw mut d).is_ok()
                            && crate::site_data::belongs(&site, &take_pwstr(d))
                        {
                            let _ = m2.DeleteCookie(&c);
                        }
                    }
                }
                Ok(())
            })),
        );
    }
}

/// Turn the built-in password saving and general (address, form) autofill on or off for
/// a tab; takes effect from its next page.
pub fn set_autofill(webview: &WebView, passwords: bool, general: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings4;
    let settings =
        unsafe { webview.webview().Settings() }.and_then(|s| s.cast::<ICoreWebView2Settings4>());
    match settings {
        Ok(s) => unsafe {
            let _ = s.SetIsPasswordAutosaveEnabled(passwords);
            let _ = s.SetIsGeneralAutofillEnabled(general);
        },
        Err(e) => eprintln!("[autofill] settings not available: {e}"),
    }
}

/// What "Clear browsing data" deletes from the WebView2 profile.
pub fn clear_kinds(
    site_data: bool,
    passwords: bool,
    autofill: bool,
) -> webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    let mut k = 0;
    if site_data {
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0;
    }
    if passwords {
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE.0;
    }
    if autofill {
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL.0;
    }
    COREWEBVIEW2_BROWSING_DATA_KINDS(k)
}

/// Clear cookies and site data (storage) of the webview's whole profile; `done` runs
/// when finished.
pub fn clear_all_site_data(webview: &WebView, done: impl FnOnce() + 'static) {
    clear_browsing_data(
        webview,
        webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE,
        done,
    );
}

/// Clear the given kinds of data from the webview's whole profile; `done` runs when
/// finished (or at once when nothing can be cleared).
pub fn clear_browsing_data(
    webview: &WebView,
    kinds: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS,
    done: impl FnOnce() + 'static,
) {
    use webview2_com::ClearBrowsingDataCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    if kinds.0 == 0 {
        done();
        return;
    }
    let profile = webview
        .webview()
        .cast::<ICoreWebView2_13>()
        .and_then(|w| unsafe { w.Profile() })
        .and_then(|p| p.cast::<ICoreWebView2Profile2>());
    let Ok(profile) = profile else {
        done();
        return;
    };
    let done = std::cell::RefCell::new(Some(done));
    let r = unsafe {
        profile.ClearBrowsingData(
            kinds,
            &ClearBrowsingDataCompletedHandler::create(Box::new(move |_| {
                if let Some(f) = done.borrow_mut().take() {
                    f();
                }
                Ok(())
            })),
        )
    };
    if let Err(e) = r {
        eprintln!("[clear] clearing browsing data failed: {e}");
    }
}

/// Open the engine's print dialog (with preview; also works for PDF files).
/// Returns false when the runtime is too old for it.
pub fn show_print_ui(webview: &WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER, ICoreWebView2_16,
    };
    unsafe {
        match webview.webview().cast::<ICoreWebView2_16>() {
            Ok(w16) => w16
                .ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER)
                .is_ok(),
            Err(_) => false,
        }
    }
}

/// Open the "Save as" dialog for the page (web page or PDF). Returns false when the runtime is
/// too old for it.
pub fn show_save_as(webview: &WebView, tab: crate::window::TabId) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_SAVE_AS_UI_RESULT_SUCCESS, ICoreWebView2_25,
    };
    use webview2_com::ShowSaveAsUICompletedHandler;
    unsafe {
        let Ok(w25) = webview.webview().cast::<ICoreWebView2_25>() else {
            return false;
        };
        w25.ShowSaveAsUI(&ShowSaveAsUICompletedHandler::create(Box::new(
            move |_, result| {
                debug_log!("[save-as] result {}", result.0);
                if result != COREWEBVIEW2_SAVE_AS_UI_RESULT_SUCCESS {
                    crate::download_hook::cancel_save_as(tab);
                }
                Ok(())
            },
        )))
        .is_ok()
    }
}

/// Watch for Save As (Ctrl+S, the page menu, the app menu) in this tab so the download hook keeps
/// the path picked in the dialog. Test hook: with `RB_SAVE_AS_DIR` set, it saves into that folder
/// without a dialog (file name from the page title, a complete page for web pages, the file itself
/// for PDFs).
pub fn attach_save_as(webview: &WebView, tab: crate::window::TabId) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_SAVE_AS_KIND_COMPLETE, COREWEBVIEW2_SAVE_AS_KIND_DEFAULT, ICoreWebView2_25,
    };
    use webview2_com::SaveAsUIShowingEventHandler;
    let test_dir = std::env::var_os("RB_SAVE_AS_DIR")
        .map(|d| std::path::PathBuf::from(d.to_string_lossy().replace('/', "\\")));
    unsafe {
        let Ok(w25) = webview.webview().cast::<ICoreWebView2_25>() else {
            return;
        };
        let mut token = 0i64;
        let _ = w25.add_SaveAsUIShowing(
            &SaveAsUIShowingEventHandler::create(Box::new(move |sender, args| {
                crate::download_hook::expect_save_as(tab);
                let (Some(args), Some(dir)) = (args, test_dir.as_ref()) else {
                    return Ok(());
                };
                let mut mime = PWSTR::null();
                args.ContentMimeType(&raw mut mime)?;
                let mime = take_pwstr(mime);
                let mut title = String::from("page");
                if let Some(core) = sender {
                    let mut t = PWSTR::null();
                    if core.DocumentTitle(&raw mut t).is_ok() {
                        title = take_pwstr(t);
                    }
                }
                let pdf = mime == "application/pdf";
                let path = dir.join(crate::save_page::file_name(&title, pdf));
                debug_log!("[save-as] {mime} -> {}", path.display());
                args.SetSuppressDefaultDialog(true)?;
                args.SetAllowReplace(true)?;
                args.SetKind(if pdf {
                    COREWEBVIEW2_SAVE_AS_KIND_DEFAULT
                } else {
                    COREWEBVIEW2_SAVE_AS_KIND_COMPLETE
                })?;
                args.SetSaveAsFilePath(&windows::core::HSTRING::from(path.as_os_str()))?;
                Ok(())
            })),
            &raw mut token,
        );
    }
}

/// The developer tools window of this page, if open. wry has no way to ask (its
/// `is_devtools_open` always says false on Windows), so this looks for a visible top-level window
/// of the tab's browser process titled "DevTools - <page address>".
pub fn devtools_window(webview: &WebView) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };
    struct Search {
        pid: u32,
        url: String,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let s = unsafe { &mut *(lp.0 as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        if pid != s.pid || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return true.into();
        }
        let mut buf = [0u16; 1024];
        let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if crate::url_util::is_devtools_title_for(&title, &s.url) {
            s.found = Some(hwnd);
            return false.into();
        }
        true.into()
    }
    unsafe {
        let core = webview.webview();
        let mut pid = 0u32;
        core.BrowserProcessId(&raw mut pid).ok()?;
        let mut url = PWSTR::null();
        core.Source(&raw mut url).ok()?;
        let mut s = Search {
            pid,
            url: take_pwstr(url),
            found: None,
        };
        let _ = EnumWindows(Some(visit), LPARAM(&raw mut s as isize));
        s.found
    }
}

/// Open the developer tools for the page, or close them when they are open.
pub fn toggle_devtools(webview: &WebView) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    match devtools_window(webview) {
        Some(hwnd) => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        None => webview.open_devtools(),
    }
}

/// An installed browser extension as the engine reports it.
#[derive(Debug, Clone)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

fn profile7(
    webview: &WebView,
) -> windows::core::Result<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Profile7> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_13;
    unsafe {
        webview
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast()
    }
}

fn extension_info(
    e: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2BrowserExtension,
) -> Option<ExtensionInfo> {
    unsafe {
        let (mut id, mut name, mut on) = (PWSTR::null(), PWSTR::null(), BOOL::default());
        e.Id(&raw mut id).ok()?;
        e.Name(&raw mut name).ok()?;
        e.IsEnabled(&raw mut on).ok()?;
        Some(ExtensionInfo {
            id: take_pwstr(id),
            name: take_pwstr(name),
            enabled: on.as_bool(),
        })
    }
}

/// The extensions installed in this webview's profile (None: the runtime cannot do extensions).
pub fn list_extensions(webview: &WebView, done: impl FnOnce(Option<Vec<ExtensionInfo>>) + 'static) {
    use webview2_com::ProfileGetBrowserExtensionsCompletedHandler;
    let Ok(p) = profile7(webview) else {
        done(None);
        return;
    };
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let d2 = done.clone();
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
        let out = hr.ok().and(list).map(|list| unsafe {
            let mut n = 0u32;
            let _ = list.Count(&raw mut n);
            (0..n)
                .filter_map(|i| list.GetValueAtIndex(i).ok())
                .filter_map(|e| extension_info(&e))
                .collect::<Vec<_>>()
        });
        if let Some(f) = d2.borrow_mut().take() {
            f(out);
        }
        Ok(())
    }));
    if unsafe { p.GetBrowserExtensions(&handler) }.is_err()
        && let Some(f) = done.borrow_mut().take()
    {
        f(None);
    }
}

/// Install the unpacked extension in `dir` (Err: the engine's error code).
pub fn add_extension(
    webview: &WebView,
    dir: &std::path::Path,
    done: impl FnOnce(Result<ExtensionInfo, String>) + 'static,
) {
    use webview2_com::ProfileAddBrowserExtensionCompletedHandler;
    let Ok(p) = profile7(webview) else {
        done(Err(
            "this version of the engine cannot load extensions".into()
        ));
        return;
    };
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let d2 = done.clone();
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
        let out = match (hr, ext.as_ref().and_then(extension_info)) {
            (Ok(()), Some(info)) => Ok(info),
            (Err(e), _) => Err(e.message()),
            (Ok(()), None) => Err("the extension could not be read".into()),
        };
        if let Some(f) = d2.borrow_mut().take() {
            f(out);
        }
        Ok(())
    }));
    let path = windows::core::HSTRING::from(dir.as_os_str());
    if let Err(e) = unsafe { p.AddBrowserExtension(&path, &handler) }
        && let Some(f) = done.borrow_mut().take()
    {
        f(Err(e.message()));
    }
}

/// Remove an installed extension, or turn it on or off (`enable` Some). `done(ok)`.
pub fn change_extension(
    webview: &WebView,
    id: &str,
    enable: Option<bool>,
    done: impl FnOnce(bool) + 'static,
) {
    use webview2_com::{
        BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    };
    let id = id.to_string();
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let finish = {
        let done = done.clone();
        move |ok: bool| {
            if let Some(f) = done.borrow_mut().take() {
                f(ok);
            }
        }
    };
    let Ok(p) = profile7(webview) else {
        finish(false);
        return;
    };
    let finish2 = finish.clone();
    let handler = webview2_com::ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(
        move |hr, list| {
            let ext = hr.ok().and(list).and_then(|list| unsafe {
                let mut n = 0u32;
                let _ = list.Count(&raw mut n);
                (0..n)
                    .filter_map(|i| list.GetValueAtIndex(i).ok())
                    .find(|e| extension_info(e).is_some_and(|info| info.id == id))
            });
            let Some(ext) = ext else {
                finish2(false);
                return Ok(());
            };
            let f3 = finish2.clone();
            let started = unsafe {
                match enable {
                    Some(on) => ext.Enable(
                        on,
                        &BrowserExtensionEnableCompletedHandler::create(Box::new(move |hr| {
                            f3(hr.is_ok());
                            Ok(())
                        })),
                    ),
                    None => ext.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(
                        move |hr| {
                            f3(hr.is_ok());
                            Ok(())
                        },
                    ))),
                }
            };
            if started.is_err() {
                finish2(false);
            }
            Ok(())
        },
    ));
    if unsafe { p.GetBrowserExtensions(&handler) }.is_err() {
        finish(false);
    }
}

/// Memory saver: ask the engine to use less memory for a hidden page (or the normal amount again).
pub fn set_memory_low(webview: &WebView, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    unsafe {
        if let Ok(w19) = webview.webview().cast::<ICoreWebView2_19>() {
            let _ = w19.SetMemoryUsageTargetLevel(if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            });
        }
    }
}

/// Memory saver: suspend a hidden page (scripts stop, memory is released). It wakes up when it is
/// shown again. `done(suspended)` runs on the UI thread.
pub fn try_suspend(webview: &WebView, done: impl FnOnce(bool) + 'static) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    unsafe {
        let Ok(w3) = webview.webview().cast::<ICoreWebView2_3>() else {
            return done(false);
        };
        let done = std::cell::Cell::new(Some(done));
        let handler = TrySuspendCompletedHandler::create(Box::new(
            move |res: windows::core::Result<()>, ok: bool| {
                if let Some(f) = done.take() {
                    f(res.is_ok() && ok);
                }
                Ok(())
            },
        ));
        if w3.TrySuspend(&handler).is_err() {
            eprintln!("[memory-saver] TrySuspend failed");
        }
    }
}

/// Whether a page is suspended right now.
pub fn is_suspended(webview: &WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    unsafe {
        let mut s = BOOL(0);
        webview
            .webview()
            .cast::<ICoreWebView2_3>()
            .and_then(|w3| w3.IsSuspended(&raw mut s))
            .is_ok()
            && s.as_bool()
    }
}

/// The engine environment a webview was created in, to create the next webviews in the same one.
pub fn environment(
    webview: &WebView,
) -> Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    unsafe {
        webview
            .webview()
            .cast::<ICoreWebView2_2>()
            .ok()?
            .Environment()
            .ok()
    }
}

/// Version of the installed WebView2 runtime (for ferrix://engines).
pub fn runtime_version() -> Option<String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
    let mut v = windows::core::PWSTR::null();
    unsafe {
        GetAvailableCoreWebView2BrowserVersionString(windows::core::PCWSTR::null(), &raw mut v)
            .ok()?;
    }
    if v.is_null() {
        return None;
    }
    Some(webview2_com::take_pwstr(v))
}
