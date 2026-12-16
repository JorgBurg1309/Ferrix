//! Startup timing: milestones since the process started, printed once each to stderr
//! ("[perf] window 85 ms"). tools/bench.py measures startup from outside (time until a page has loaded).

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
    START.get().map(|s| s.elapsed().as_millis()).unwrap_or(0)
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
        eprintln!("[perf] {name} {} ms", elapsed_ms());
    }
}
