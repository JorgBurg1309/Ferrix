//! Built-in ad and tracker blocker: EasyList + EasyPrivacy (bundled, Adblock Plus syntax)
//! matched with the `adblock` crate. Every request of a page goes through `should_block`
//! (WebView2 WebResourceRequested); a blocked request gets an empty 403 answer. The user
//! can turn blocking off per site (`allow_site`) or altogether.

use crate::url_util;
use crate::window::TabId;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const EASYLIST: &str = include_str!("../assets/filters/easylist.txt");
pub const EASYPRIVACY: &str = include_str!("../assets/filters/easyprivacy.txt");

/// Build a matching engine from filter lists (takes a moment for the full lists).
pub fn build_engine(lists: &[&str]) -> adblock::Engine {
    let mut set = adblock::lists::FilterSet::new(false);
    for list in lists {
        set.add_filter_list(list.to_string(), adblock::lists::ParseOptions::default());
    }
    adblock::Engine::new_with_filter_set(set)
}

/// The adblock request type for a WebView2 resource context (`COREWEBVIEW2_WEB_RESOURCE_CONTEXT`).
pub fn request_type(context: i32) -> &'static str {
    match context {
        1 => "document",
        2 => "stylesheet",
        3 => "image",
        4 | 9 => "media", // MEDIA, TEXT_TRACK
        5 => "font",
        6 => "script",
        7 | 8 | 10 => "xmlhttprequest", // XHR, FETCH, EVENT_SOURCE
        11 => "websocket",
        14 => "ping",
        15 => "csp_report",
        _ => "other",
    }
}

#[derive(Default)]
pub struct Blocker {
    engine: OnceLock<adblock::Engine>,
    /// Blocking on, for normal and private windows (`[normal, private]`).
    enabled: [AtomicBool; 2],
    /// Sites (see `url_util::site_key`) where blocking is off, per profile.
    allowed: Mutex<[HashSet<String>; 2]>,
    /// The page each tab shows (or is loading): the "source" of its requests.
    pages: Mutex<HashMap<TabId, String>>,
    /// Requests blocked on each tab's current page.
    blocked: Mutex<HashMap<TabId, u32>>,
    /// Send "Do Not Track" / Global Privacy Control signals (`[normal, private]`); the
    /// request hook that runs the blocker also adds their headers.
    privacy_signals: [AtomicBool; 2],
    /// Requests blocked in normal windows per day (days since 1970, UTC), for the new tab
    /// page's "Bead blocked N trackers this week". Private windows are not counted.
    days: Mutex<BTreeMap<i64, u64>>,
    days_dirty: AtomicBool,
}

/// File (in the profile folder) with the per-day blocked counts.
pub const STATS_FILE: &str = "bead_stats.json";
/// Days of counts kept on disk.
const KEEP_DAYS: i64 = 14;

/// Today as days since 1970 (UTC).
pub fn today() -> i64 {
    crate::storage::now_ms().div_euclid(86_400_000)
}

pub type SharedBlocker = Arc<Blocker>;

impl Blocker {
    pub fn new(enabled: bool, allowed_sites: &[String]) -> SharedBlocker {
        let b = Blocker::default();
        b.enabled[0].store(enabled, Ordering::Relaxed);
        b.enabled[1].store(enabled, Ordering::Relaxed);
        if let Ok(mut a) = b.allowed.lock() {
            let set: HashSet<String> = allowed_sites.iter().cloned().collect();
            a[0] = set.clone();
            a[1] = set;
        }
        Arc::new(b)
    }

    /// Build the engine from the bundled lists on a background thread; until it is ready
    /// nothing is blocked.
    pub fn load_bundled(self: &SharedBlocker) {
        let me = self.clone();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            // Tests (and power users) can add rules from a file.
            let extra = std::env::var("RB_FILTERS_EXTRA")
                .ok()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .unwrap_or_default();
            let engine = build_engine(&[EASYLIST, EASYPRIVACY, &extra]);
            let _ = me.engine.set(engine);
            eprintln!("[blocker] filter lists ready in {:?}", start.elapsed());
        });
    }

    #[cfg(test)]
    pub fn with_rules(rules: &str) -> SharedBlocker {
        let b = Blocker::new(true, &[]);
        let _ = b.engine.set(build_engine(&[rules]));
        b
    }

    pub fn ready(&self) -> bool {
        self.engine.get().is_some()
    }

    pub fn set_enabled(&self, private: bool, on: bool) {
        self.enabled[usize::from(private)].store(on, Ordering::Relaxed);
    }

    pub fn set_privacy_signals(&self, private: bool, on: bool) {
        self.privacy_signals[usize::from(private)].store(on, Ordering::Relaxed);
    }

    pub fn privacy_signals(&self, private: bool) -> bool {
        self.privacy_signals[usize::from(private)].load(Ordering::Relaxed)
    }

    pub fn enabled(&self, private: bool) -> bool {
        self.enabled[usize::from(private)].load(Ordering::Relaxed)
    }

    /// Turn blocking off (`allow = true`) or on again for a site.
    pub fn allow_site(&self, private: bool, site: &str, allow: bool) {
        if let Ok(mut a) = self.allowed.lock() {
            let set = &mut a[usize::from(private)];
            if allow {
                set.insert(site.to_string());
            } else {
                set.remove(site);
            }
        }
    }

    pub fn site_allowed(&self, private: bool, site: &str) -> bool {
        self.allowed
            .lock()
            .is_ok_and(|a| a[usize::from(private)].contains(site))
    }

    /// A tab starts loading `url` as its page: requests now come from it, and the
    /// blocked count starts again.
    pub fn set_page(&self, tab: TabId, url: &str) {
        if let Ok(mut p) = self.pages.lock() {
            p.insert(tab, url.to_string());
        }
        if let Ok(mut b) = self.blocked.lock() {
            b.remove(&tab);
        }
    }

    pub fn forget_tab(&self, tab: TabId) {
        if let Ok(mut p) = self.pages.lock() {
            p.remove(&tab);
        }
        if let Ok(mut b) = self.blocked.lock() {
            b.remove(&tab);
        }
    }

    pub fn blocked_count(&self, tab: TabId) -> u32 {
        self.blocked
            .lock()
            .ok()
            .and_then(|b| b.get(&tab).copied())
            .unwrap_or(0)
    }

    /// Whether a request of a tab's page should be blocked (and count it if so).
    pub fn should_block(&self, private: bool, tab: TabId, url: &str, kind: &str) -> bool {
        if !self.enabled(private) {
            return false;
        }
        let Some(engine) = self.engine.get() else {
            return false;
        };
        let page = self
            .pages
            .lock()
            .ok()
            .and_then(|p| p.get(&tab).cloned())
            .unwrap_or_default();
        let mut kind = kind;
        if kind == "document" {
            if url == page || page.is_empty() {
                // The page itself (the user asked for it).
                return false;
            }
            kind = "subdocument";
        }
        if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("ws")) {
            return false;
        }
        if let Some(site) = url_util::site_key(&page)
            && self.site_allowed(private, &site)
        {
            return false;
        }
        let Ok(req) = adblock::request::Request::new(url, &page, kind, "GET") else {
            return false;
        };
        let block = engine.check_network_request(&req).should_block();
        if block && let Ok(mut b) = self.blocked.lock() {
            *b.entry(tab).or_default() += 1;
        }
        if block && !private {
            self.count_day(today());
        }
        block
    }

    fn count_day(&self, day: i64) {
        if let Ok(mut d) = self.days.lock() {
            *d.entry(day).or_default() += 1;
            d.retain(|k, _| *k > day - KEEP_DAYS);
            self.days_dirty.store(true, Ordering::Relaxed);
        }
    }

    /// Restore the per-day counts saved by `take_stats`.
    pub fn load_stats(&self, days: BTreeMap<i64, u64>) {
        if let Ok(mut d) = self.days.lock() {
            for (k, v) in days {
                *d.entry(k).or_default() += v;
            }
        }
    }

    pub fn stats_dirty(&self) -> bool {
        self.days_dirty.load(Ordering::Relaxed)
    }

    /// The per-day counts to save, when they changed since the last call.
    pub fn take_stats(&self) -> Option<BTreeMap<i64, u64>> {
        if !self.days_dirty.swap(false, Ordering::Relaxed) {
            return None;
        }
        self.days.lock().ok().map(|d| d.clone())
    }

    /// Requests blocked in normal windows over the seven days up to `today`.
    pub fn blocked_week(&self, today: i64) -> u64 {
        self.days
            .lock()
            .map(|d| d.range(today - 6..=today).map(|(_, v)| v).sum())
            .unwrap_or(0)
    }

    /// CSS that hides the ad elements EasyList names for this page's site (cosmetic
    /// filtering, site-specific rules only); None when there is nothing to hide.
    pub fn hiding_css(&self, private: bool, page: &str) -> Option<String> {
        if !self.enabled(private) {
            return None;
        }
        if let Some(site) = url_util::site_key(page)
            && self.site_allowed(private, &site)
        {
            return None;
        }
        let res = self.engine.get()?.url_cosmetic_resources(page);
        let mut sel: Vec<&String> = res
            .hide_selectors
            .iter()
            .filter(|s| !res.exceptions.contains(*s))
            .collect();
        if sel.is_empty() {
            return None;
        }
        sel.sort();
        let list: Vec<&str> = sel.iter().map(|s| s.as_str()).collect();
        Some(format!("{}{{display:none!important}}", list.join(",")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "\
||ads.example^
/banner/*$image
||tracker.test^$third-party
@@||ads.example/ok.js
example.com##.ad-box
";

    #[test]
    fn blocks_by_rule_and_counts() {
        let b = Blocker::with_rules(RULES);
        b.set_page(1, "https://news.test/a");
        assert!(b.should_block(false, 1, "https://ads.example/x.js", "script"));
        assert!(
            !b.should_block(false, 1, "https://ads.example/ok.js", "script"),
            "exception"
        );
        assert!(b.should_block(false, 1, "https://cdn.test/banner/1.png", "image"));
        assert!(
            !b.should_block(false, 1, "https://cdn.test/banner/1.js", "script"),
            "image only"
        );
        assert!(b.should_block(false, 1, "https://tracker.test/p", "xmlhttprequest"));
        assert!(!b.should_block(false, 1, "https://news.test/app.js", "script"));
        assert_eq!(b.blocked_count(1), 3);
        b.set_page(1, "https://tracker.test/");
        assert_eq!(b.blocked_count(1), 0, "new page, new count");
        assert!(
            !b.should_block(false, 1, "https://tracker.test/p", "xmlhttprequest"),
            "first party"
        );
    }

    #[test]
    fn page_itself_and_off_switches() {
        let b = Blocker::with_rules(RULES);
        b.set_page(2, "https://ads.example/");
        assert!(
            !b.should_block(false, 2, "https://ads.example/", "document"),
            "the page"
        );
        b.set_page(3, "https://news.test/");
        assert!(
            b.should_block(false, 3, "https://ads.example/frame", "document"),
            "iframe"
        );
        b.allow_site(false, "news.test", true);
        assert!(!b.should_block(false, 3, "https://ads.example/x.js", "script"));
        assert!(
            b.should_block(true, 3, "https://ads.example/x.js", "script"),
            "per profile"
        );
        b.allow_site(false, "news.test", false);
        assert!(b.should_block(false, 3, "https://ads.example/x.js", "script"));
        b.set_enabled(false, false);
        assert!(!b.should_block(false, 3, "https://ads.example/x.js", "script"));
    }

    #[test]
    fn hides_site_specific_elements() {
        let b = Blocker::with_rules(RULES);
        assert_eq!(
            b.hiding_css(false, "https://www.example.com/").as_deref(),
            Some(".ad-box{display:none!important}")
        );
        assert_eq!(b.hiding_css(false, "https://other.test/"), None);
    }

    #[test]
    fn request_types() {
        assert_eq!(request_type(6), "script");
        assert_eq!(request_type(8), "xmlhttprequest");
        assert_eq!(request_type(7), "xmlhttprequest");
        assert_eq!(request_type(1), "document");
        assert_eq!(request_type(99), "other");
    }

    #[test]
    fn bundled_lists_parse() {
        // The real lists: a known ad server is blocked, a normal page is not.
        let b = Blocker::new(true, &[]);
        let _ = b.engine.set(build_engine(&[EASYLIST, EASYPRIVACY]));
        b.set_page(1, "https://news.test/");
        assert!(b.should_block(
            false,
            1,
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "script"
        ));
        assert!(b.should_block(
            false,
            1,
            "https://www.google-analytics.com/analytics.js",
            "script"
        ));
        assert!(!b.should_block(false, 1, "https://news.test/style.css", "stylesheet"));
    }

    #[test]
    fn counts_blocked_requests_per_day() {
        let b = Blocker::with_rules("||ads.example^");
        assert!(b.should_block(false, 1, "https://ads.example/x.js", "script"));
        assert!(b.should_block(true, 1, "https://ads.example/x.js", "script"));
        let day = today();
        assert_eq!(b.blocked_week(day), 1, "private windows are not counted");
        let saved = b.take_stats().unwrap();
        assert!(b.take_stats().is_none(), "nothing new to save");
        let c = Blocker::with_rules("");
        let mut old = saved.clone();
        old.insert(day - 7, 50); // outside the week
        old.insert(day - 6, 2);
        c.load_stats(old);
        assert_eq!(c.blocked_week(day), 3);
    }
}
