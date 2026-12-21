// SPDX-License-Identifier: GPL-3.0-or-later
//! Memory saver (item 41): background tabs that have not been looked at for a while are
//! suspended (WebView2 TrySuspend: scripts stop, memory is released) until they are shown again.
//! Tabs playing sound, with typed but unsent form input, still loading or with developer tools
//! open are never suspended.

use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Timeouts offered in settings, in minutes (0 = off).
pub const CHOICES: [u32; 6] = [0, 5, 15, 30, 60, 120];
pub const DEFAULT_MINUTES: u32 = 30;

/// Nearest offered choice (settings files may hold anything).
pub fn normalize(minutes: u32) -> u32 {
    if minutes == 0 {
        return 0;
    }
    *CHOICES[1..]
        .iter()
        .min_by_key(|c| c.abs_diff(minutes))
        .unwrap_or(&DEFAULT_MINUTES)
}

/// What the memory saver needs to know about one tab.
#[derive(Debug, Clone, Copy, Default)]
pub struct TabState {
    /// The tab is the one shown in its window (and the window is not minimized).
    pub visible: bool,
    /// When the tab stopped being visible.
    pub hidden_since: Option<Instant>,
    pub suspended: bool,
    pub audible: bool,
    /// The user typed into a form on the page and has not submitted it.
    pub form_dirty: bool,
    pub loading: bool,
    pub devtools: bool,
    /// Nothing worth suspending (no page loaded yet, internal pages are tiny).
    pub trivial: bool,
}

/// The timeout for a setting (None = off). Test hook: `RB_MEMORY_SAVER_SECS` sets it in seconds.
pub fn timeout(minutes: u32) -> Option<Duration> {
    if let Some(secs) = std::env::var("RB_MEMORY_SAVER_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        return Some(Duration::from_secs(secs));
    }
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
}

/// How often to look for tabs to suspend: a tenth of the timeout, between 1 s and 60 s.
pub fn check_interval(timeout: Option<Duration>) -> Duration {
    timeout.map_or(Duration::from_secs(60), |t| {
        (t / 10).clamp(Duration::from_secs(1), Duration::from_secs(60))
    })
}

/// Could this tab be suspended later, so the timer has to keep looking? A background page that
/// is not asleep yet (whether it may sleep right now is `should_suspend`'s business: sound, a
/// typed form or loading only hold it off for a while). A tab without a page that is not loading
/// one stays out until it gets one (`arm` then).
pub fn may_suspend_later(t: &TabState) -> bool {
    !t.visible && !t.suspended && (!t.trivial || t.loading)
}

/// The memory saver's timer: `arm(true)` asks for a check `every` from now (an earlier pending
/// check stays: arming again never postpones it), `arm(false)` drops the pending one. Each check
/// calls `tick` once, which arms it again only while some tab may still be suspended, so an idle
/// browser with nothing to put to sleep gets no wake-ups at all.
static TIMER: OnceLock<Sender<bool>> = OnceLock::new();

/// Start the timer thread. `tick` returns false once the app is gone (the thread then ends).
pub fn start_timer(every: Duration, tick: impl Fn() -> bool + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    if TIMER.set(tx).is_ok() {
        std::thread::spawn(move || run_timer(&rx, every, tick));
    }
}

/// Ask for a check (`true`), or say none is needed (`false`). Does nothing before `start_timer`.
pub fn arm(on: bool) {
    if let Some(tx) = TIMER.get() {
        let _ = tx.send(on);
    }
}

fn run_timer(rx: &Receiver<bool>, every: Duration, tick: impl Fn() -> bool) {
    let mut next: Option<Instant> = None;
    loop {
        let msg = match next {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            },
        };
        match msg {
            Some(true) => {
                next.get_or_insert_with(|| Instant::now() + every);
            }
            Some(false) => next = None,
            None => {
                next = None;
                if !tick() {
                    return;
                }
            }
        }
    }
}

/// Should this tab be suspended now?
pub fn should_suspend(t: &TabState, timeout: Option<Duration>, now: Instant) -> bool {
    let Some(timeout) = timeout else { return false };
    if t.visible || t.suspended || t.audible || t.form_dirty || t.loading || t.devtools || t.trivial
    {
        return false;
    }
    t.hidden_since
        .is_some_and(|since| now.saturating_duration_since(since) >= timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden_for(mins: u64) -> (TabState, Instant) {
        let now = Instant::now() + Duration::from_secs(10_000);
        let t = TabState {
            hidden_since: now.checked_sub(Duration::from_secs(mins * 60)),
            ..Default::default()
        };
        (t, now)
    }

    // The timeout as `timeout` returns it (None = off).
    #[allow(clippy::unnecessary_wraps)]
    fn mins(m: u64) -> Option<Duration> {
        Some(Duration::from_secs(m * 60))
    }

    #[test]
    fn the_timer_ticks_only_while_armed_and_rearming_never_postpones() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::{Arc, mpsc};
        let ticks = Arc::new(AtomicU32::new(0));
        let (tx, rx) = mpsc::channel();
        let t = ticks.clone();
        let every = Duration::from_millis(60);
        std::thread::spawn(move || {
            run_timer(&rx, every, move || {
                t.fetch_add(1, Ordering::SeqCst);
                true
            });
        });
        // Not armed: no ticks.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(ticks.load(Ordering::SeqCst), 0);
        // Armed, and armed again faster than `every`: still one tick on time, then quiet.
        for _ in 0..4 {
            tx.send(true).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(ticks.load(Ordering::SeqCst), 1);
        // Armed and dropped again: nothing.
        tx.send(true).unwrap();
        tx.send(false).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(ticks.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_background_pages_keep_the_timer_going() {
        let bg = TabState {
            hidden_since: Some(Instant::now()),
            ..Default::default()
        };
        assert!(may_suspend_later(&bg));
        assert!(may_suspend_later(&TabState {
            audible: true,
            form_dirty: true,
            ..bg
        }));
        assert!(!may_suspend_later(&TabState {
            visible: true,
            ..bg
        }));
        assert!(!may_suspend_later(&TabState {
            suspended: true,
            ..bg
        }));
        assert!(!may_suspend_later(&TabState {
            trivial: true,
            ..bg
        }));
        assert!(may_suspend_later(&TabState {
            trivial: true,
            loading: true,
            ..bg
        }));
    }

    #[test]
    fn suspends_after_timeout() {
        let (t, now) = hidden_for(31);
        assert!(should_suspend(&t, mins(30), now));
        let (t, now) = hidden_for(29);
        assert!(!should_suspend(&t, mins(30), now));
    }

    #[test]
    fn off_never_suspends() {
        let (t, now) = hidden_for(500);
        assert!(!should_suspend(&t, None, now));
    }

    #[test]
    fn protected_tabs_stay_awake() {
        let (base, now) = hidden_for(120);
        for t in [
            TabState {
                visible: true,
                ..base
            },
            TabState {
                suspended: true,
                ..base
            },
            TabState {
                audible: true,
                ..base
            },
            TabState {
                form_dirty: true,
                ..base
            },
            TabState {
                loading: true,
                ..base
            },
            TabState {
                devtools: true,
                ..base
            },
            TabState {
                trivial: true,
                ..base
            },
            TabState {
                hidden_since: None,
                ..base
            },
        ] {
            assert!(!should_suspend(&t, mins(5), now), "{t:?}");
        }
        assert!(should_suspend(&base, mins(5), now));
    }

    #[test]
    fn normalize_picks_nearest_choice() {
        assert_eq!(normalize(0), 0);
        assert_eq!(normalize(30), 30);
        assert_eq!(normalize(1), 5);
        assert_eq!(normalize(50), 60);
        assert_eq!(normalize(10_000), 120);
    }

    #[test]
    fn interval_scales_with_timeout() {
        assert_eq!(check_interval(mins(5)), Duration::from_secs(30));
        assert_eq!(
            check_interval(Some(Duration::from_secs(5))),
            Duration::from_secs(1)
        );
        assert_eq!(check_interval(mins(120)), Duration::from_secs(60));
        assert_eq!(check_interval(None), Duration::from_secs(60));
    }
}
