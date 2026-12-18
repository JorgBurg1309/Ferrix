//! Browsing history: one entry per URL with title, favicon, visit count and
//! last-visit time, most recent first, capped at `MAX_ENTRIES`. Stored as an automerge
//! document (`history.automerge`, a map of entries by URL) so other devices can merge it;
//! `entries` is the view the app reads, rebuilt after a merge.

use crate::crdt::Doc;
use crate::storage::{Storage, now_ms};
use crate::url_util;
use automerge::transaction::Transactable;
use automerge::{ObjType, ScalarValue};
use serde::{Deserialize, Serialize};

/// Before sync: the JSON file, migrated once into the document (and kept as `.pre-sync`).
pub const HISTORY_FILE: &str = "history.json";
pub const HISTORY_DOC: &str = "history.automerge";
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

/// The JSON file before sync.
#[derive(Deserialize, Default)]
struct Legacy {
    #[serde(default)]
    entries: Vec<HistoryEntry>,
    #[serde(default)]
    cleared: i64,
}

#[derive(Debug, Clone)]
pub struct History {
    /// Most recently visited first. The URL is an entry's sync identity.
    entries: Vec<HistoryEntry>,
    doc: Doc,
}

impl Default for History {
    fn default() -> Self {
        History {
            entries: Vec::new(),
            doc: Doc::new(HISTORY_DOC, &[("entries", ObjType::Map)]),
        }
    }
}

impl History {
    pub fn load(storage: &Storage) -> History {
        if let Some(doc) = Doc::open(storage, HISTORY_DOC) {
            let mut h = History {
                doc,
                entries: Vec::new(),
            };
            h.rebuild();
            return h;
        }
        // Once: the JSON history into a new document, the old file kept as `.pre-sync`.
        let had_file = storage.exists(HISTORY_FILE);
        let legacy: Legacy = storage.load(HISTORY_FILE);
        let mut h = History::default();
        let _ = h.doc.am.put(automerge::ROOT, "cleared", legacy.cleared);
        let mut entries = legacy.entries;
        entries.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
        entries.dedup_by(|a, b| a.url == b.url);
        entries.truncate(MAX_ENTRIES);
        for e in &entries {
            h.write_entry(e);
        }
        h.entries = entries;
        if had_file {
            match h.doc.write_now(storage) {
                Ok(()) => {
                    let _ = storage.rename(HISTORY_FILE, "history.json.pre-sync");
                }
                Err(e) => eprintln!("[history] migration not saved ({e}); the JSON file stays"),
            }
        }
        h
    }

    /// Saves the changes since the last save; returns them (for the sync service).
    pub fn save(&mut self, storage: &Storage) -> Vec<u8> {
        self.doc.save(storage)
    }

    /// The document, for syncing with other devices. Call `rebuild` after changing it.
    pub fn doc_mut(&mut self) -> &mut Doc {
        &mut self.doc
    }

    /// The view from the document: entries visited after the last "clear all", newest first,
    /// capped (the oldest beyond the cap leave the document too, the same on every device).
    pub fn rebuild(&mut self) {
        let map = self.doc.root("entries");
        let cleared = self.doc.max_int(&automerge::ROOT, "cleared").unwrap_or(0);
        let mut entries: Vec<HistoryEntry> = self
            .doc
            .keys(&map)
            .into_iter()
            .filter_map(|url| {
                let m = self.doc.map(&map, &url)?;
                let last_visit = self.doc.max_int(&m, "last")?;
                Some(HistoryEntry {
                    title: self.doc.str(&m, "title").unwrap_or_default(),
                    favicon: self.doc.str(&m, "favicon"),
                    visit_count: u32::try_from(self.doc.max_int(&m, "visits").unwrap_or(1)).unwrap_or(u32::MAX).max(1),
                    last_visit,
                    url,
                })
            })
            .collect();
        // Newest first; the URL breaks ties so every device keeps the same ones.
        entries.sort_by(|a, b| b.last_visit.cmp(&a.last_visit).then_with(|| a.url.cmp(&b.url)));
        let (keep, drop): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .enumerate()
            .partition(|(i, e)| *i < MAX_ENTRIES && e.last_visit > cleared);
        for (_, e) in drop {
            let _ = self.doc.am.delete(&map, e.url.as_str());
        }
        self.entries = keep.into_iter().map(|(_, e)| e).collect();
    }

    /// `e` into the document as a new entry (migration).
    fn write_entry(&mut self, e: &HistoryEntry) {
        let map = self.doc.root("entries");
        let Ok(m) = self.doc.am.put_object(&map, e.url.as_str(), ObjType::Map) else { return };
        let am = &mut self.doc.am;
        let _ = am.put(&m, "title", e.title.as_str());
        let _ = am.put(&m, "last", e.last_visit);
        let _ = am.put(&m, "visits", ScalarValue::counter(i64::from(e.visit_count)));
        if let Some(f) = &e.favicon {
            let _ = am.put(&m, "favicon", f.as_str());
        }
    }

    fn put_str(&mut self, url: &str, key: &str, value: Option<&str>) {
        let map = self.doc.root("entries");
        if let Some(m) = self.doc.map(&map, url) {
            let _ = match value {
                Some(v) => self.doc.am.put(&m, key, v),
                None => self.doc.am.delete(&m, key),
            };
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
        // In the document: a visit counts up (devices' visits add up), the time is the
        // newest; a URL new here gets its entry.
        let map = self.doc.root("entries");
        match self.doc.map(&map, url) {
            Some(m) => {
                let am = &mut self.doc.am;
                let _ = am.increment(&m, "visits", 1);
                let _ = am.put(&m, "last", now);
                if !title.trim().is_empty() {
                    let _ = am.put(&m, "title", title);
                }
            }
            None => self.write_entry(&entry),
        }
        self.entries.insert(0, entry);
        for gone in self.entries.split_off(MAX_ENTRIES.min(self.entries.len())) {
            let _ = self.doc.am.delete(&map, gone.url.as_str());
        }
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
                self.put_str(url, "title", Some(title));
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
                self.put_str(url, "favicon", favicon);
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
        let map = self.doc.root("entries");
        for url in urls {
            let _ = self.doc.am.delete(&map, url.as_str());
        }
        let before = self.entries.len();
        self.entries.retain(|e| !urls.contains(&e.url));
        before - self.entries.len()
    }

    /// Removes everything; on other devices too, visits from before now (the time is kept).
    pub fn clear(&mut self) {
        let map = self.doc.root("entries");
        for e in &self.entries {
            let _ = self.doc.am.delete(&map, e.url.as_str());
        }
        let _ = self.doc.am.put(automerge::ROOT, "cleared", now_ms());
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn migration_keeps_every_entry() {
        let dir = TempDir::new("hist-migrate");
        let st = Storage::on_disk(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(
            dir.0.join(HISTORY_FILE),
            r#"{"entries":[
                {"url":"https://a.test/","title":"A","visit_count":3,"last_visit":20},
                {"url":"https://b.test/","title":"B","favicon":"data:f","visit_count":1,"last_visit":30}
            ]}"#,
        )
        .unwrap();
        let old = History::load(&st);
        assert_eq!(old.entries()[0].url, "https://b.test/");
        assert!(dir.0.join("history.json.pre-sync").is_file());
        let again = History::load(&st);
        assert_eq!(again.entries(), old.entries());
        assert_eq!(again.get("https://a.test/").unwrap().visit_count, 3);
        assert_eq!(again.get("https://b.test/").unwrap().favicon.as_deref(), Some("data:f"));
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
        let mut l = History::load(&st);
        l.rebuild();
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
