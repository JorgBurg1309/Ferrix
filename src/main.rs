// Hide the console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod automation;
mod blocker;
mod bookmark_html;
mod bookmarks;
mod closed_tabs;
mod download_hook;
mod downloads;
mod frame;
mod history;
mod internal_pages;
mod ipc;
mod nav_errors;
mod net;
mod omnibox;
mod page_menu;
mod permissions;
mod pip;
mod popups;
mod privacy_signals;
mod profile;
mod reader;
mod save_page;
mod screenshot;
mod session;
mod settings;
mod site_data;
mod spellcheck;
mod storage;
mod tab_groups;
mod tab_search;
mod tabs;
mod url_util;
mod win_register;
mod window;
mod wv2;

use app::{App, UserEvent};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};

fn main() {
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
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    app::cleanup_stale_private_dirs();
    let mut app = App::new(event_loop.create_proxy(), storage::default_data_dir());
    automation::start(event_loop.create_proxy());

    // Command-line URLs (or search terms) to open at startup.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let private = args.iter().any(|a| a == "--private");
    let startup: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .filter_map(|a| url_util::resolve_input(a, url_util::SearchEngine::default()))
        .collect();
    let mut startup = Some(startup);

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
            }
            _ => {}
        }
        if app.windows.is_empty() {
            app.flush();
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
