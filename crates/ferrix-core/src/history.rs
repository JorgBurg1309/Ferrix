// SPDX-License-Identifier: GPL-3.0-or-later
//! Browsing history: one entry per URL with title, favicon, visit count and
//! last-visit time, most recent first, capped at `MAX_ENTRIES`. Stored as automerge documents so
//! other devices can merge them: one per 90-day period (`history-<period>.automerge`, synced as
//! `history:<period>`) holding that period's visits. A document only grows while its period is
//! current, and periods older than `KEEP_PERIODS` are dropped whole, on every device, so the
//! history on disk stays bounded (a single document would keep every visit and deletion forever).
//! `entries` is the view the app reads: visits add up over the periods, the newest title wins.

use crate::crdt::Doc;
use crate::storage::{Storage, now_ms};
use crate::sync::engine::HISTORY;
use crate::url_util;
use automerge::transaction::Transactable;
use automerge::{ObjType, ScalarValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Before sync: the JSON file, migrated once into the documents (and kept as `.pre-sync`).
pub const HISTORY_FILE: &str = "history.json";
/// Development builds kept the history in one document; migrated like the JSON file.
const SINGLE_DOC: &str = "history.automerge";
pub const MAX_ENTRIES: usize = 5000;
const PERIOD_MS: i64 = 90 * 24 * 60 * 60 * 1000;
/// Periods kept before the current one: history reaches back 12 to 15 months.
const KEEP_PERIODS: i64 = 4;

/// The period a time (ms since the Unix epoch) falls in.
fn period(ms: i64) -> i64 {
    ms.div_euclid(PERIOD_MS)
}

fn file_of(p: i64) -> String {
    format!("history-{p}.automerge")
}

fn sync_name(p: i64) -> String {
    format!("{HISTORY}{p}")
}

/// The period of a synced history document's name (`history:<period>`).
fn period_of(name: &str) -> Option<i64> {
    name.strip_prefix(HISTORY)?.parse().ok()
}

/// Whether `name` is a history document too old to keep (at time `now`): it is neither kept nor
/// synced any more.
pub fn expired(name: &str, now: i64) -> bool {
    period_of(name).is_some_and(|p| p < period(now) - KEEP_PERIODS)
}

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

#[derive(Debug, Clone, Default)]
pub struct History {
    /// Most recently visited first. The URL is an entry's sync identity.
    entries: Vec<HistoryEntry>,
    /// The documents by period, oldest first.
    docs: BTreeMap<i64, Doc>,
}

/// The entries of one document, as they are in it (visits in its period only).
fn read(doc: &Doc) -> Vec<HistoryEntry> {
    let map = doc.root("entries");
    doc.keys(&map)
        .into_iter()
        .filter_map(|url| {
            let m = doc.map(&map, &url)?;
            Some(HistoryEntry {
                title: doc.str(&m, "title").unwrap_or_default(),
                favicon: doc.str(&m, "favicon"),
                visit_count: u32::try_from(doc.max_int(&m, "visits").unwrap_or(1))
                    .unwrap_or(u32::MAX)
                    .max(1),
                last_visit: doc.max_int(&m, "last")?,
                url,
            })
        })
        .collect()
}

/// `e` into `doc` as a new entry.
fn write_entry(doc: &mut Doc, e: &HistoryEntry) {
    let map = doc.root("entries");
    let Ok(m) = doc.am.put_object(&map, e.url.as_str(), ObjType::Map) else {
        return;
    };
    let am = &mut doc.am;
    let _ = am.put(&m, "title", e.title.as_str());
    let _ = am.put(&m, "last", e.last_visit);
    let _ = am.put(&m, "visits", ScalarValue::counter(i64::from(e.visit_count)));
    if let Some(f) = &e.favicon {
        let _ = am.put(&m, "favicon", f.as_str());
    }
}

impl History {
    pub fn load(storage: &Storage) -> History {
        let now = period(now_ms());
        let mut h = History::default();
        // shortcut: only looks three years back for files of dropped periods; older ones stay.
        for p in now - KEEP_PERIODS - 12..now - KEEP_PERIODS {
            if storage.exists(&file_of(p)) {
                let _ = storage.remove(&file_of(p));
            }
        }
        for p in now - KEEP_PERIODS..=now + 1 {
            if let Some(doc) = Doc::open(storage, &file_of(p)) {
                h.docs.insert(p, doc);
            }
        }
        if h.docs.is_empty() {
            h.migrate(storage);
        }
        h.rebuild();
        h
    }

    /// Once: the single document of development builds, or else the JSON history, into the
    /// period documents; the old file is kept with a `.pre-sync` suffix.
    fn migrate(&mut self, storage: &Storage) {
        let (old, entries, cleared) = if let Some(doc) = Doc::open(storage, SINGLE_DOC) {
            (
                SINGLE_DOC,
                read(&doc),
                doc.max_int(&automerge::ROOT, "cleared").unwrap_or(0),
            )
        } else if storage.exists(HISTORY_FILE) {
            let legacy: Legacy = storage.load(HISTORY_FILE);
            (HISTORY_FILE, legacy.entries, legacy.cleared)
        } else {
            return;
        };
        let now = period(now_ms());
        let mut entries: Vec<HistoryEntry> = entries
            .into_iter()
            .filter(|e| e.last_visit > cleared)
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
        entries.dedup_by(|a, b| a.url == b.url);
        entries.truncate(MAX_ENTRIES);
        for e in &entries {
            // Visits older than the kept periods count in the oldest one.
            write_entry(self.doc(period(e.last_visit).max(now - KEEP_PERIODS)), e);
        }
        let saved = self
            .docs
            .values_mut()
            .try_for_each(|d| d.write_now(storage));
        match saved {
            Ok(()) => {
                let _ = storage.rename(old, &format!("{old}.pre-sync"));
            }
            Err(e) => eprintln!("[history] migration not saved ({e}); {old} stays"),
        }
    }

    /// The document of period `p`, new if there is none yet.
    fn doc(&mut self, p: i64) -> &mut Doc {
        self.docs
            .entry(p)
            .or_insert_with(|| Doc::new(file_of(p), &[("entries", ObjType::Map)]))
    }

    /// Saves the changes since the last save; returns them by sync name (for the sync service).
    pub fn save(&mut self, storage: &Storage) -> Vec<(String, Vec<u8>)> {
        self.docs
            .iter_mut()
            .map(|(p, d)| (sync_name(*p), d.save(storage)))
            .filter(|(_, b)| !b.is_empty())
            .collect()
    }

    /// Every document in full, by sync name (the sync service starts from these).
    pub fn sync_docs(&mut self) -> Vec<(String, Vec<u8>)> {
        self.docs
            .iter_mut()
            .map(|(p, d)| (sync_name(*p), d.full()))
            .collect()
    }

    /// Another device's changes to document `name` (`history:<period>`). Returns whether
    /// anything changed; the view is rebuilt then.
    pub fn merge(&mut self, name: &str, bytes: &[u8]) -> bool {
        let Some(p) = period_of(name).filter(|_| !expired(name, now_ms())) else {
            return false;
        };
        let changed = self.doc(p).merge_bytes(bytes);
        if changed {
            self.rebuild();
        }
        changed
    }

    /// The view from the documents: entries visited after the last "clear all", newest first,
    /// capped (the oldest beyond the cap leave the documents too, the same on every device).
    pub fn rebuild(&mut self) {
        let cleared = self
            .docs
            .values()
            .filter_map(|d| d.max_int(&automerge::ROOT, "cleared"))
            .max()
            .unwrap_or(0);
        let mut by_url: HashMap<String, HistoryEntry> = HashMap::new();
        // Oldest period first, so newer titles and favicons win.
        for doc in self.docs.values() {
            for e in read(doc) {
                match by_url.get_mut(&e.url) {
                    Some(m) => {
                        m.visit_count = m.visit_count.saturating_add(e.visit_count);
                        m.last_visit = m.last_visit.max(e.last_visit);
                        if !e.title.is_empty() {
                            m.title = e.title;
                        }
                        if e.favicon.is_some() {
                            m.favicon = e.favicon;
                        }
                    }
                    None => {
                        by_url.insert(e.url.clone(), e);
                    }
                }
            }
        }
        let mut entries: Vec<HistoryEntry> = by_url.into_values().collect();
        // Newest first; the URL breaks ties so every device keeps the same ones.
        entries.sort_by(|a, b| {
            b.last_visit
                .cmp(&a.last_visit)
                .then_with(|| a.url.cmp(&b.url))
        });
        let (keep, drop): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .enumerate()
            .partition(|(i, e)| *i < MAX_ENTRIES && e.last_visit > cleared);
        for (_, e) in drop {
            self.delete(&e.url);
        }
        self.entries = keep.into_iter().map(|(_, e)| e).collect();
    }

    /// `url` out of every document.
    fn delete(&mut self, url: &str) {
        for doc in self.docs.values_mut() {
            let map = doc.root("entries");
            if doc.map(&map, url).is_some() {
                let _ = doc.am.delete(&map, url);
            }
        }
    }

    /// Sets `key` of `url`'s entry in the newest document that has it; `None` removes it from all.
    fn put_str(&mut self, url: &str, key: &str, value: Option<&str>) {
        for doc in self.docs.values_mut().rev() {
            let map = doc.root("entries");
            if let Some(m) = doc.map(&map, url) {
                match value {
                    Some(v) => {
                        let _ = doc.am.put(&m, key, v);
                        return;
                    }
                    None => {
                        let _ = doc.am.delete(&m, key);
                    }
                }
            }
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
        // In this period's document: a visit counts up (devices' visits add up), the time is the
        // newest; a URL new to the period gets its entry there.
        let doc = self.doc(period(now));
        let map = doc.root("entries");
        match doc.map(&map, url) {
            Some(m) => {
                let am = &mut doc.am;
                let _ = am.increment(&m, "visits", 1);
                let _ = am.put(&m, "last", now);
                if !title.trim().is_empty() {
                    let _ = am.put(&m, "title", title);
                }
            }
            None => write_entry(
                doc,
                &HistoryEntry {
                    visit_count: 1,
                    ..entry.clone()
                },
            ),
        }
        self.entries.insert(0, entry);
        for gone in self.entries.split_off(MAX_ENTRIES.min(self.entries.len())) {
            self.delete(&gone.url);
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
        for url in urls {
            self.delete(url);
        }
        let before = self.entries.len();
        self.entries.retain(|e| !urls.contains(&e.url));
        before - self.entries.len()
    }

    /// Removes everything; on other devices too, visits from before now (the time is kept).
    pub fn clear(&mut self) {
        for e in std::mem::take(&mut self.entries) {
            self.delete(&e.url);
        }
        let now = now_ms();
        let _ = self
            .doc(period(now))
            .am
            .put(automerge::ROOT, "cleared", now);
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
        assert_eq!(
            again.get("https://b.test/").unwrap().favicon.as_deref(),
            Some("data:f")
        );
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
        let now = now_ms();
        h.record_visit("https://a.com/", "A", now - 10);
        h.record_visit("https://b.com/", "B", now);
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

    #[test]
    fn visits_in_different_periods_add_up() {
        let now = now_ms();
        let mut h = History::default();
        h.record_visit("https://a.com/", "Old title", now - PERIOD_MS);
        h.record_visit("https://a.com/", "New title", now);
        h.record_visit("https://a.com/", "", now + 1);
        assert_eq!(h.docs.len(), 2);
        h.rebuild();
        let a = h.get("https://a.com/").unwrap();
        assert_eq!(
            (a.visit_count, a.last_visit, a.title.as_str()),
            (3, now + 1, "New title")
        );
        // Another device gets the same view from the documents.
        let mut other = History::default();
        for (name, bytes) in h.sync_docs() {
            assert!(name.starts_with(HISTORY));
            assert!(other.merge(&name, &bytes));
        }
        assert_eq!(other.entries(), h.entries());
        // Removing and favicons reach every period.
        assert!(h.set_favicon("https://a.com/", Some("f")));
        assert_eq!(h.remove(&["https://a.com/".into()]), 1);
        h.rebuild();
        assert!(h.is_empty());
    }

    #[test]
    fn old_periods_are_dropped_and_not_merged() {
        let dir = TempDir::new("hist-expire");
        let st = Storage::on_disk(&dir.0);
        let now = now_ms();
        let mut h = History::load(&st);
        // Three years of browsing, a visit a week.
        let week = 7 * 24 * 60 * 60 * 1000;
        for i in 0..156 {
            h.record_visit(&format!("https://site{i}.com/"), "", now - (155 - i) * week);
        }
        let old = h.sync_docs().into_iter().next().unwrap();
        h.save(&st);
        crate::storage::flush_writes();
        let files = std::fs::read_dir(&dir.0).unwrap().count();
        assert!(files > 10, "a document per period: {files}");
        let mut l = History::load(&st);
        let files = std::fs::read_dir(&dir.0).unwrap().count();
        assert!(
            files <= (KEEP_PERIODS + 1) as usize,
            "old periods gone from disk: {files}"
        );
        assert!(l.get("https://site155.com/").is_some());
        assert!(
            l.get("https://site0.com/").is_none(),
            "three years back is too old"
        );
        assert!(
            l.entries()
                .iter()
                .all(|e| e.last_visit > now - (KEEP_PERIODS + 1) * PERIOD_MS)
        );
        // A device that still has an old period cannot bring it back.
        assert!(expired(&old.0, now));
        assert!(!l.merge(&old.0, &old.1));
        assert!(!expired(&sync_name(period(now)), now));
        assert!(!expired("bookmarks", now));
    }

    #[test]
    fn migration_from_a_single_document() {
        let dir = TempDir::new("hist-single");
        let st = Storage::on_disk(&dir.0);
        let now = now_ms();
        let mut single = Doc::new(SINGLE_DOC, &[("entries", ObjType::Map)]);
        let e = |url: &str, last| HistoryEntry {
            url: url.into(),
            title: "T".into(),
            favicon: None,
            visit_count: 4,
            last_visit: last,
        };
        write_entry(&mut single, &e("https://new.test/", now));
        write_entry(&mut single, &e("https://old.test/", now - 10 * PERIOD_MS));
        single.write_now(&st).unwrap();
        let h = History::load(&st);
        assert_eq!(
            h.len(),
            2,
            "visits from long ago count in the oldest period kept"
        );
        assert_eq!(h.get("https://new.test/").unwrap().visit_count, 4);
        assert!(dir.0.join("history.automerge.pre-sync").is_file());
        assert_eq!(History::load(&st).entries(), h.entries());
    }
}
