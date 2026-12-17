//! Browsing history: one entry per URL with title, favicon, visit count and
//! last-visit time, most recent first, capped at `MAX_ENTRIES`.

use crate::storage::{Storage, Tombstone, bury, now_ms};
use crate::url_util;
use serde::{Deserialize, Serialize};

pub const HISTORY_FILE: &str = "history.json";
pub const MAX_ENTRIES: usize = 5000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub favicon: Option<String>,
    #[serde(default = "one")]
    pub visit_count: u32,
    /// Milliseconds since the Unix epoch.
    pub last_visit: i64,
}

fn one() -> u32 {
    1
}

/// A tile on the new tab page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TopSite {
    /// Site key (host without "www."), used to hide the tile.
    pub site: String,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct History {
    /// Most recently visited first. The URL is an entry's sync identity.
    entries: Vec<HistoryEntry>,
    /// Removed URLs, for a later sync.
    #[serde(default)]
    deleted: Vec<Tombstone>,
    /// When all history was last cleared (ms): visits before it are gone on every device.
    #[serde(default)]
    cleared: i64,
}

impl History {
    pub fn load(storage: &Storage) -> History {
        let mut h: History = storage.load(HISTORY_FILE);
        h.entries.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
        h.entries.truncate(MAX_ENTRIES);
        h
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(HISTORY_FILE, self) {
            eprintln!("[history] save failed: {e}");
        }
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn get(&self, url: &str) -> Option<&HistoryEntry> {
        self.entries.iter().find(|e| e.url == url)
    }

    /// Record a visit. Returns false (and records nothing) for URLs that
    /// don't belong in history (internal pages, about:, data:, ...).
    pub fn record_visit(&mut self, url: &str, title: &str, now: i64) -> bool {
        if !url_util::is_recordable(url) {
            return false;
        }
        let mut entry = match self.entries.iter().position(|e| e.url == url) {
            Some(i) => {
                let mut e = self.entries.remove(i);
                e.visit_count = e.visit_count.saturating_add(1);
                e
            }
            None => HistoryEntry {
                url: url.to_string(),
                title: String::new(),
                favicon: None,
                visit_count: 0,
                last_visit: now,
            },
        };
        if entry.visit_count == 0 {
            entry.visit_count = 1;
        }
        if !title.trim().is_empty() {
            entry.title = title.to_string();
        }
        entry.last_visit = now;
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_ENTRIES);
        true
    }

    /// Update the title of an existing entry. Returns true if changed.
    pub fn set_title(&mut self, url: &str, title: &str) -> bool {
        if title.trim().is_empty() {
            return false;
        }
        match self.entries.iter_mut().find(|e| e.url == url) {
            Some(e) if e.title != title => {
                e.title = title.to_string();
                true
            }
            _ => false,
        }
    }

    /// Update the favicon of an existing entry. Returns true if changed.
    pub fn set_favicon(&mut self, url: &str, favicon: Option<&str>) -> bool {
        match self.entries.iter_mut().find(|e| e.url == url) {
            Some(e) if e.favicon.as_deref() != favicon => {
                e.favicon = favicon.map(str::to_string);
                true
            }
            _ => false,
        }
    }

    /// Case-insensitive search: every whitespace-separated word must appear in
    /// the title or URL. Empty query returns everything. Most recent first.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&HistoryEntry> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.entries
            .iter()
            .filter(|e| {
                if words.is_empty() {
                    return true;
                }
                let hay = format!("{}\n{}", e.title.to_lowercase(), e.url.to_lowercase());
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .take(limit)
            .collect()
    }

    /// Most visited sites for the new tab page: one tile per site (all its pages' visits
    /// count), showing the site's most visited page; ties go to the most recent site.
    /// Sites in `hidden` (removed by the user) are left out.
    pub fn top_sites(&self, n: usize, hidden: &[String]) -> Vec<TopSite> {
        let mut sites: Vec<(TopSite, u32, u32)> = Vec::new(); // (tile, total, best)
        let mut index: std::collections::HashMap<String, usize> = Default::default();
        // Entries are most recent first, so sites appear in recency order.
        for e in &self.entries {
            let Some(site) = url_util::site_key(&e.url) else {
                continue;
            };
            if hidden.contains(&site) {
                continue;
            }
            if let Some(&i) = index.get(&site) {
                let (tile, total, best) = &mut sites[i];
                *total += e.visit_count;
                if e.visit_count > *best {
                    *best = e.visit_count;
                    tile.url = e.url.clone();
                    tile.title = e.title.clone();
                    tile.favicon = e.favicon.clone().or(tile.favicon.take());
                } else if tile.favicon.is_none() {
                    tile.favicon = e.favicon.clone();
                }
            } else {
                index.insert(site.clone(), sites.len());
                let tile = TopSite {
                    site,
                    url: e.url.clone(),
                    title: e.title.clone(),
                    favicon: e.favicon.clone(),
                };
                sites.push((tile, e.visit_count, e.visit_count));
            }
        }
        // Stable sort keeps recency order among equal totals.
        sites.sort_by_key(|(_, total, _)| std::cmp::Reverse(*total));
        sites.into_iter().take(n).map(|(t, _, _)| t).collect()
    }

    /// Remove entries by URL. Returns how many were removed.
    pub fn remove(&mut self, urls: &[String]) -> usize {
        let now = now_ms();
        for url in urls {
            bury(&mut self.deleted, url.clone(), now);
        }
        let before = self.entries.len();
        self.entries.retain(|e| !urls.contains(&e.url));
        before - self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.deleted.clear();
        self.cleared = now_ms();
    }

    pub fn deleted(&self) -> &[Tombstone] {
        &self.deleted
    }

    pub fn cleared(&self) -> i64 {
        self.cleared
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn removals_leave_tombstones() {
        let mut h = History::default();
        h.record_visit("https://a.test/", "A", 1);
        h.remove(&["https://a.test/".to_string()]);
        assert_eq!(h.deleted()[0].id, "https://a.test/");
        h.clear();
        assert!(h.deleted().is_empty());
        assert!(h.cleared() > 0);
    }

    #[test]
    fn records_and_dedupes() {
        let mut h = History::default();
        assert!(h.record_visit("https://a.com/", "A", 1));
        assert!(h.record_visit("https://b.com/", "B", 2));
        assert!(h.record_visit("https://a.com/", "", 3));
        assert_eq!(h.len(), 2);
        let a = &h.entries()[0];
        assert_eq!(a.url, "https://a.com/");
        assert_eq!(a.title, "A", "empty title must not overwrite");
        assert_eq!(a.visit_count, 2);
        assert_eq!(a.last_visit, 3);
        assert_eq!(h.entries()[1].url, "https://b.com/");
    }

    #[test]
    fn skips_unrecordable() {
        let mut h = History::default();
        assert!(!h.record_visit("http://ferrix.history/", "History", 1));
        assert!(!h.record_visit("about:blank", "", 1));
        assert!(!h.record_visit("data:text/html,x", "", 1));
        assert!(h.is_empty());
    }

    #[test]
    fn title_and_favicon_updates() {
        let mut h = History::default();
        h.record_visit("https://a.com/", "", 1);
        assert!(h.set_title("https://a.com/", "Hello"));
        assert!(!h.set_title("https://a.com/", "Hello"));
        assert!(!h.set_title("https://a.com/", " "));
        assert!(!h.set_title("https://zzz.com/", "x"));
        assert!(h.set_favicon("https://a.com/", Some("https://a.com/f.ico")));
        assert_eq!(h.get("https://a.com/").unwrap().title, "Hello");
        assert_eq!(
            h.get("https://a.com/").unwrap().favicon.as_deref(),
            Some("https://a.com/f.ico")
        );
    }

    #[test]
    fn search_matches_all_words_case_insensitive() {
        let mut h = History::default();
        h.record_visit("https://www.rust-lang.org/", "Rust Programming Language", 1);
        h.record_visit("https://docs.rs/serde", "serde - Rust", 2);
        h.record_visit("https://example.com/", "Example Domain", 3);
        assert_eq!(h.search("", 10).len(), 3);
        let r = h.search("RUST", 10);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].url, "https://docs.rs/serde", "most recent first");
        assert_eq!(h.search("rust language", 10).len(), 1);
        assert_eq!(h.search("example.com", 10).len(), 1);
        assert_eq!(h.search("nothing", 10).len(), 0);
        assert_eq!(h.search("", 2).len(), 2);
    }

    #[test]
    fn remove_and_clear() {
        let mut h = History::default();
        h.record_visit("https://a.com/", "A", 1);
        h.record_visit("https://b.com/", "B", 2);
        assert_eq!(h.remove(&["https://a.com/".into(), "https://x/".into()]), 1);
        assert_eq!(h.len(), 1);
        h.clear();
        assert!(h.is_empty());
    }

    #[test]
    fn capped_size() {
        let mut h = History::default();
        for i in 0..(MAX_ENTRIES + 10) {
            h.record_visit(&format!("https://site{i}.com/"), "", i as i64);
        }
        assert_eq!(h.len(), MAX_ENTRIES);
        // oldest dropped
        assert!(h.get("https://site0.com/").is_none());
        assert!(
            h.get(&format!("https://site{}.com/", MAX_ENTRIES + 9))
                .is_some()
        );
    }

    #[test]
    fn top_sites_by_count_then_recency() {
        let mut h = History::default();
        h.record_visit("https://a.com/", "", 1);
        h.record_visit("https://b.com/", "", 2);
        h.record_visit("https://b.com/", "", 3);
        h.record_visit("https://c.com/", "", 4);
        let t: Vec<_> = h.top_sites(2, &[]).into_iter().map(|e| e.url).collect();
        assert_eq!(t, vec!["https://b.com/", "https://c.com/"]);
    }

    #[test]
    fn top_sites_one_tile_per_site() {
        let mut h = History::default();
        h.record_visit("https://a.com/", "A home", 1);
        h.record_visit("https://www.a.com/x", "A x", 2);
        h.record_visit("https://www.a.com/x", "A x", 3);
        h.record_visit("https://b.com/", "B", 4);
        h.record_visit("https://b.com/", "B", 5);
        h.record_visit("http://ferrix.history/", "History", 6);
        h.record_visit("http://ferrix.history/", "History", 7);
        h.record_visit("http://ferrix.history/", "History", 8);
        let t = h.top_sites(8, &[]);
        let sites: Vec<_> = t.iter().map(|s| s.site.as_str()).collect();
        // a.com: 3 visits over two pages beats b.com's 2; internal pages never show.
        assert_eq!(sites, vec!["a.com", "b.com"]);
        assert_eq!(
            t[0].url, "https://www.a.com/x",
            "the most visited page of the site"
        );
        assert_eq!(t[0].title, "A x");
        let t = h.top_sites(8, &["a.com".to_string()]);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].site, "b.com");
    }

    #[test]
    fn persistence_round_trip() {
        let t = TempDir::new("history");
        let st = Storage::on_disk(&t.0);
        let mut h = History::load(&st);
        h.record_visit("https://a.com/", "A", 10);
        h.record_visit("https://b.com/", "B", 20);
        h.save(&st);
        let l = History::load(&st);
        assert_eq!(l.len(), 2);
        assert_eq!(l.entries()[0].url, "https://b.com/");
        assert_eq!(l.get("https://a.com/").unwrap().title, "A");
    }

    #[test]
    fn memory_storage_does_not_persist() {
        let st = Storage::memory();
        let mut h = History::load(&st);
        h.record_visit("https://a.com/", "A", 10);
        h.save(&st);
        assert!(History::load(&st).is_empty());
    }
}
