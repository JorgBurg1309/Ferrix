// Hide the console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod automation;
mod blocker;
mod bookmark_html;
mod bookmarks;
mod closed_tabs;
#[cfg(test)]
mod contrast;
mod design_tokens;
mod download_hook;
mod downloads;
mod engine;
mod extensions;
mod frame;
mod history;
mod internal_pages;
mod ipc;
mod memory_saver;
mod nav_errors;
mod net;
mod omnibox;
mod page_menu;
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
mod storage;
mod tab_drop;
mod tab_groups;
mod tab_search;
mod tabs;
mod url_util;
mod win_dialogs;
#[cfg(any(test, feature = "servo-engine"))]
mod win_keys;
mod win_register;
mod window;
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
            std::process::exit(if win_register::register() { 0 } else { 1 });
        }
        win_register::unregister();
        return;
    }
    // Command-line links (or search words, or files) to open.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let private = args.iter().any(|a| a == "--private");
    let cwd = std::env::current_dir().unwrap_or_default();
    let inputs = single_instance::inputs_from_args(&args, &cwd, |p| p.exists());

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
    let mut app = App::new(event_loop.create_proxy(), data_dir);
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
                    app.on_resized(window_id)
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
