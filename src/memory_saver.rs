//! Memory saver (item 41): background tabs that have not been looked at for a while are
//! suspended (WebView2 TrySuspend: scripts stop, memory is released) until they are shown again.
//! Tabs playing sound, with typed but unsent form input, still loading or with developer tools
//! open are never suspended.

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
    (minutes > 0).then(|| Duration::from_secs(minutes as u64 * 60))
}

/// How often to look for tabs to suspend: a tenth of the timeout, between 1 s and 60 s.
pub fn check_interval(timeout: Option<Duration>) -> Duration {
    timeout.map_or(Duration::from_secs(60), |t| {
        (t / 10).clamp(Duration::from_secs(1), Duration::from_secs(60))
    })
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
            hidden_since: Some(now - Duration::from_secs(mins * 60)),
            ..Default::default()
        };
        (t, now)
    }

    fn mins(m: u64) -> Option<Duration> {
        Some(Duration::from_secs(m * 60))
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
