// SPDX-License-Identifier: GPL-3.0-or-later
//! Ferrix core: the logic shared by Ferrix for Windows and Ferrix for Android.
// Same pedantic-lint exceptions as the desktop app (src/main.rs), for the code that moved here.
#![allow(
    // Library-only lints: this code was written as part of the app, where they never applied.
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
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

pub mod blocker;
pub mod bookmark_html;
pub mod bookmarks;
pub mod crdt;
pub mod history;
pub mod omnibox;
pub mod storage;
pub mod sync;
pub mod tab_search;
pub mod url_util;
