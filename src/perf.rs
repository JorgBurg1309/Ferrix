// SPDX-License-Identifier: GPL-3.0-or-later
//! Startup timing: milestones since the process started, printed once each to stderr in debug
//! builds, and in release builds with FERRIX_PERF=1 ("[perf] window 85 ms"). tools/bench.py measures startup from outside (time until a page has loaded).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();
/// Milestones already printed (bit per milestone).
static DONE: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
pub enum Mark {
    /// The browser window exists.
    Window = 0,
    /// The toolbar UI finished loading.
    Toolbar = 1,
    /// The first tab's page finished loading.
    FirstPage = 2,
}

/// Call first thing in main.
pub fn start() {
    let _ = START.set(Instant::now());
}

/// Milliseconds since `start`.
pub fn elapsed_ms() -> u128 {
    START.get().map_or(0, |s| s.elapsed().as_millis())
}

/// Print a milestone the first time it is reached.
pub fn mark(m: Mark) {
    let bit = 1 << (m as u32);
    if DONE.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        let name = match m {
            Mark::Window => "window",
            Mark::Toolbar => "toolbar",
            Mark::FirstPage => "first-page",
        };
        // Release builds print them only for tools/bench.py (FERRIX_PERF=1).
        if cfg!(debug_assertions) || std::env::var_os("FERRIX_PERF").is_some() {
            eprintln!("[perf] {name} {} ms", elapsed_ms());
        }
    }
}

/// Whether timing lines are printed (debug builds, or FERRIX_PERF set).
pub fn enabled() -> bool {
    cfg!(debug_assertions) || std::env::var_os("FERRIX_PERF").is_some()
}

/// Print a named moment ("[perf] <name> <ms since start> ms"), every time it happens.
pub fn mark_named(name: &str) {
    if enabled() {
        eprintln!("[perf] {name} {} ms", elapsed_ms());
    }
}
