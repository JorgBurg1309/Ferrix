// SPDX-License-Identifier: GPL-3.0-or-later
// Hide the console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Pedantic lints (`cargo clippy --all-targets -- -D warnings -W clippy::pedantic`) allowed on
// purpose, each for the reason given; a few more are allowed where they apply (wv2.rs, url_util.rs,
// downloads.rs, frame.rs).
#![allow(
    // Docs name products and Windows APIs (WebView2, EasyList, TrySuspend) in prose.
    clippy::doc_markdown,
    // Pixel, DPI, byte and time math converts between f64 (CSS px, scale factors) and the integer
    // types of Win32 and WebView2 on purpose; the values are bounded (screen coordinates, sizes).
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    // `Default::default()` in struct literals reads better than repeating long type names.
    clippy::default_trait_access,
    // Handlers take the messages and settings they are given by value, as they come from the
    // event loop and IPC.
    clippy::needless_pass_by_value,
    // The IPC, shortcut, menu and automation dispatchers are one long `match` each by design.
    clippy::too_many_lines,
    // `assert!(x.is_empty())` in tests says what it checks.
    clippy::assert_is_empty,
    // `a = b.clone()` on short strings and lists; `clone_from` would only save an allocation.
    clippy::assigning_clones,
    // Geometry (x, y, w, h) and colour (r, g, b) code uses the usual one-letter names.
    clippy::many_single_char_names,
    // `s += &format!(..)` in the HTML builders reads better than `write!` plus an ignored result.
    clippy::format_push_string,
    // Settings and per-tab state are plain flags, mirrored to JSON and the UI.
    clippy::struct_excessive_bools,
    // Small helper items sit next to the code that uses them.
    clippy::items_after_statements
)]

/// A progress or diagnostic message on stderr, for debug builds and test runs only: compiled out
/// of release builds (which have no console). Errors use `eprintln!` and stay in every build.
macro_rules! debug_log {
    ($($arg:tt)*) => {
        if cfg!(debug_assertions) {
            eprintln!($($arg)*);
        }
    };
}

// Shared with Ferrix for Android; aliased here so `crate::storage` etc. keep working.
use ferrix_core::{
    blocker, bookmark_html, bookmarks, history, omnibox, storage, tab_search, url_util,
};

mod app;
mod automation;
mod closed_tabs;
#[cfg(test)]
mod contrast;
mod design_tokens;
mod download_hook;
mod downloads;
mod engine;
mod extension_store;
mod extensions;
mod float;
mod frame;
mod internal_pages;
mod ipc;
mod memory_saver;
mod nav_errors;
mod net;
mod page_menu;
mod password_import;
mod perf;
mod permissions;
mod pip;
mod popups;
mod privacy_signals;
mod profile;
mod reader;
mod real_input;
mod save_page;
mod screenshot;
#[cfg(feature = "servo-engine")]
mod servo_engine;
mod session;
mod settings;
mod single_instance;
mod site_data;
mod spellcheck;
mod sync_service;
mod tab_drop;
mod tab_groups;
mod tabs;
mod win_dialogs;
#[cfg(any(test, feature = "servo-engine"))]
mod win_keys;
mod win_register;
mod window;
mod update;
mod wv2;

use app::{App, UserEvent};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};

fn main() {
    perf::start();
    // Installer hooks: register with Windows as a browser, or remove that, then exit.
    if let Some(flag) = std::env::args()
        .nth(1)
        .filter(|a| a == "--register" || a == "--unregister")
    {
        if flag == "--register" {
            std::process::exit(i32::from(!win_register::register()));
        }
        win_register::unregister();
        return;
    }
    // Command-line links (or search words, or files) to open.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let private = args.iter().any(|a| a == "--private");
    let cwd = std::env::current_dir().unwrap_or_default();
    let inputs = single_instance::inputs_from_args(&args, &cwd, std::path::Path::exists);

    // Ferrix already runs with this profile: it opens the links, this process ends.
    let data_dir = storage::default_data_dir();
    let request = single_instance::Request {
        inputs: inputs.clone(),
        private,
    };
    let server = match single_instance::claim(&data_dir, &request) {
        single_instance::Claim::Forwarded => return,
        single_instance::Claim::First(server) => server,
    };

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    app::cleanup_stale_private_dirs();
    let mut app = App::new(event_loop.create_proxy(), data_dir, private);
    app.warm_up_engines();
    app.apply_newtab_look();
    automation::start(event_loop.create_proxy());
    let proxy = event_loop.create_proxy();
    server.serve(move |r| {
        let _ = proxy.send_event(UserEvent::OtherInstance(r));
    });

    let mut startup = Some(app.resolve_inputs(&inputs, private));

    // Dirty stores are flushed at most this often (and on exit).
    const FLUSH_INTERVAL: Duration = Duration::from_secs(2);
    let mut flush_deadline: Option<Instant> = None;

    event_loop.run(move |event, target, control_flow| {
        match event {
            Event::NewEvents(StartCause::Init) => {
                let urls = startup.take().unwrap_or_default();
                if !app.startup(target, private, urls) {
                    eprintln!(
                        "Failed to open the browser window (is the WebView2 runtime installed?)"
                    );
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                window_id, event, ..
            } => match event {
                WindowEvent::CloseRequested => {
                    app.close_window(window_id);
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    app.on_resized(window_id);
                }
                WindowEvent::Focused(true) => app.on_focused(window_id),
                WindowEvent::ThemeChanged(_) => app.apply_theme(),
                _ => {}
            },
            Event::UserEvent(ev) => {
                app.handle_user_event(target, ev);
            }
            Event::LoopDestroyed => {
                app.flush();
                app.cleanup_private_data(true);
                storage::flush_writes();
                #[cfg(feature = "servo-engine")]
                {
                    app.drop_all_tabs();
                    servo_engine::shutdown();
                }
            }
            _ => {}
        }
        if app.windows.is_empty() {
            app.flush();
            storage::flush_writes();
            *control_flow = ControlFlow::Exit;
            return;
        }
        // Debounced persistence.
        if app.is_dirty() {
            let deadline = *flush_deadline.get_or_insert_with(|| Instant::now() + FLUSH_INTERVAL);
            if Instant::now() >= deadline {
                app.flush();
                flush_deadline = None;
                *control_flow = ControlFlow::Wait;
            } else {
                *control_flow = ControlFlow::WaitUntil(deadline);
            }
        } else {
            flush_deadline = None;
            *control_flow = ControlFlow::Wait;
        }
    });
}
