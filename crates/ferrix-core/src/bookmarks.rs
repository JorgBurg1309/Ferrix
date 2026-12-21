// SPDX-License-Identifier: GPL-3.0-or-later
//! Bookmarks: a flat, ordered list (the bookmarks bar shows them in order), stored as an
//! automerge document (`bookmarks.automerge`) so other devices can merge it: a map of
//! bookmarks by guid plus a list of guids for the order. The `items` list is the view the
//! app reads; every change goes to both, and the view is rebuilt after a merge.

use crate::crdt::Doc;
use crate::storage::{Storage, new_guid, now_ms};
use automerge::transaction::Transactable;
use automerge::{ObjId, ObjType, ReadDoc, Value};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Before sync: the JSON file, migrated once into the document (and kept as `.pre-sync`).
pub const BOOKMARKS_FILE: &str = "bookmarks.json";
pub const BOOKMARKS_DOC: &str = "bookmarks.automerge";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: u64,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub favicon: Option<String>,
    #[serde(default)]
    pub created: i64,
    /// Sync identity, the same on every device (`id` is only this device's handle).
    #[serde(default)]
    pub guid: String,
    /// Last change of title or URL (ms).
    #[serde(default)]
    pub modified: i64,
}

/// The JSON file before sync.
#[derive(Deserialize, Default)]
struct Legacy {
    #[serde(default)]
    items: Vec<Bookmark>,
    #[serde(default)]
    next_id: u64,
}

#[derive(Debug, Clone)]
pub struct Bookmarks {
    items: Vec<Bookmark>,
    next_id: u64,
    /// This device's id for each guid, kept while the app runs.
    ids: HashMap<String, u64>,
    doc: Doc,
}

impl Default for Bookmarks {
    fn default() -> Self {
        Bookmarks {
            items: Vec::new(),
            next_id: 1,
            ids: HashMap::new(),
            doc: new_doc(),
        }
    }
}

fn new_doc() -> Doc {
    Doc::new(BOOKMARKS_DOC, &[("items", ObjType::Map), ("order", ObjType::List)])
}

impl Bookmarks {
    pub fn load(storage: &Storage) -> Bookmarks {
        if let Some(doc) = Doc::open(storage, BOOKMARKS_DOC) {
            let mut b = Bookmarks {
                doc,
                ..Bookmarks::default()
            };
            b.rebuild();
            return b;
        }
        Self::migrate(storage)
    }

    /// The JSON bookmarks into a new document, once: every field and the order kept, the old
    /// file kept as `bookmarks.json.pre-sync`.
    fn migrate(storage: &Storage) -> Bookmarks {
        let had_file = storage.exists(BOOKMARKS_FILE);
        let legacy: Legacy = storage.load(BOOKMARKS_FILE);
        let mut b = Bookmarks::default();
        for mut item in legacy.items {
            if item.guid.is_empty() {
                item.guid = new_guid();
                item.modified = item.created;
            }
            if b.ids.contains_key(&item.guid) || b.is_bookmarked(&item.url) {
                continue;
            }
            b.ids.insert(item.guid.clone(), item.id);
            b.write_item(&item);
            let order = b.doc.root("order");
            let at = b.doc.am.length(&order);
            let _ = b.doc.am.insert(&order, at, item.guid.as_str());
            b.items.push(item);
        }
        let max = b.items.iter().map(|i| i.id).max().unwrap_or(0);
        b.next_id = legacy.next_id.max(max + 1).max(1);
        if had_file {
            match b.doc.write_now(storage) {
                Ok(()) => {
                    let _ = storage.rename(BOOKMARKS_FILE, "bookmarks.json.pre-sync");
                }
                Err(e) => eprintln!("[bookmarks] migration not saved ({e}); the JSON file stays"),
            }
        }
        b
    }

    /// Saves the changes since the last save; returns them (for the sync service).
    pub fn save(&mut self, storage: &Storage) -> Vec<u8> {
        self.doc.save(storage)
    }

    /// The document, for syncing with other devices. Call `rebuild` after changing it.
    pub fn doc_mut(&mut self) -> &mut Doc {
        &mut self.doc
    }

    /// The view from the document: the order list first (each guid once), then bookmarks the
    /// list lacks. Two bookmarks of one address (added on two devices) keep the first in that
    /// order; the other is deleted, the same choice on every device.
    pub fn rebuild(&mut self) {
        let items = self.doc.root("items");
        let order = self.doc.root("order");
        let mut guids = self.doc.strings(&order);
        let mut rest: Vec<(i64, String)> = self
            .doc
            .keys(&items)
            .into_iter()
            .map(|g| {
                let created = self.doc.map(&items, &g).and_then(|m| self.doc.max_int(&m, "created"));
                (created.unwrap_or(0), g)
            })
            .collect();
        rest.sort();
        guids.extend(rest.into_iter().map(|(_, g)| g));
        let mut seen = HashSet::new();
        let mut urls = HashSet::new();
        let mut view = Vec::new();
        let mut duplicates = Vec::new();
        for guid in guids {
            if !seen.insert(guid.clone()) {
                continue;
            }
            let Some(m) = self.doc.map(&items, &guid) else { continue };
            let url = self.doc.str(&m, "url").unwrap_or_default();
            if url.is_empty() {
                continue;
            }
            if !urls.insert(url.clone()) {
                duplicates.push(guid);
                continue;
            }
            let id = *self.ids.entry(guid.clone()).or_insert_with(|| {
                let id = self.next_id;
                self.next_id += 1;
                id
            });
            view.push(Bookmark {
                id,
                title: self.doc.str(&m, "title").unwrap_or_else(|| url.clone()),
                favicon: self.doc.str(&m, "favicon"),
                created: self.doc.max_int(&m, "created").unwrap_or(0),
                modified: self.doc.max_int(&m, "modified").unwrap_or(0),
                url,
                guid,
            });
        }
        self.items = view;
        for guid in duplicates {
            self.forget(&guid);
        }
    }

    fn item_map(&mut self, guid: &str) -> Option<ObjId> {
        let items = self.doc.root("items");
        self.doc.map(&items, guid)
    }

    /// Writes all fields of `b` into its map in the document (made if missing).
    fn write_item(&mut self, b: &Bookmark) {
        let items = self.doc.root("items");
        let m = match self.doc.map(&items, &b.guid) {
            Some(m) => m,
            None => match self.doc.am.put_object(&items, b.guid.as_str(), ObjType::Map) {
                Ok(m) => m,
                Err(_) => return,
            },
        };
        let am = &mut self.doc.am;
        let _ = am.put(&m, "title", b.title.as_str());
        let _ = am.put(&m, "url", b.url.as_str());
        let _ = am.put(&m, "created", b.created);
        let _ = am.put(&m, "modified", b.modified);
        match &b.favicon {
            Some(f) => {
                let _ = am.put(&m, "favicon", f.as_str());
            }
            None => {
                let _ = am.delete(&m, "favicon");
            }
        }
    }

    /// Takes `guid` out of the document: its map and every place in the order.
    fn forget(&mut self, guid: &str) {
        let items = self.doc.root("items");
        let _ = self.doc.am.delete(&items, guid);
        self.unlist(guid);
    }

    fn unlist(&mut self, guid: &str) {
        let order = self.doc.root("order");
        for i in (0..self.doc.am.length(&order)).rev() {
            let here = matches!(self.doc.am.get(&order, i), Ok(Some((Value::Scalar(s), _))) if s.as_str() == Some(guid));
            if here {
                let _ = self.doc.am.delete(&order, i);
            }
        }
    }

    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn find_by_url(&self, url: &str) -> Option<&Bookmark> {
        self.items.iter().find(|b| b.url == url)
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn get(&self, id: u64) -> Option<&Bookmark> {
        self.items.iter().find(|b| b.id == id)
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.find_by_url(url).is_some()
    }

    /// Add a bookmark at the end. If the URL is already bookmarked, returns the
    /// existing id unchanged. Empty titles fall back to the URL.
    pub fn add(&mut self, title: &str, url: &str, favicon: Option<&str>, now: i64) -> u64 {
        if let Some(b) = self.find_by_url(url) {
            return b.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        let title = if title.trim().is_empty() {
            url.to_string()
        } else {
            title.trim().to_string()
        };
        let b = Bookmark {
            id,
            title,
            url: url.to_string(),
            favicon: favicon.map(str::to_string),
            created: now,
            guid: new_guid(),
            modified: now,
        };
        self.ids.insert(b.guid.clone(), id);
        self.write_item(&b);
        let order = self.doc.root("order");
        let at = self.doc.am.length(&order);
        let _ = self.doc.am.insert(&order, at, b.guid.as_str());
        self.items.push(b);
        id
    }

    /// Add bookmarks read from a file at the end, skipping addresses already bookmarked.
    /// Returns how many were added.
    pub fn import(&mut self, items: &[crate::bookmark_html::Imported], now: i64) -> usize {
        let mut added = 0;
        for b in items {
            if self.is_bookmarked(&b.url) {
                continue;
            }
            let id = self.add(&b.title, &b.url, b.icon.as_deref(), now);
            if let Some(added_ms) = b.added_ms
                && let Some(i) = self.items.iter().position(|i| i.id == id)
            {
                self.items[i].created = added_ms;
                if let Some(m) = self.item_map(&self.items[i].guid.clone()) {
                    let _ = self.doc.am.put(&m, "created", added_ms);
                }
            }
            added += 1;
        }
        added
    }

    pub fn remove(&mut self, id: u64) -> bool {
        self.remove_where(|b| b.id == id)
    }

    pub fn remove_url(&mut self, url: &str) -> bool {
        self.remove_where(|b| b.url == url)
    }

    fn remove_where(&mut self, gone: impl Fn(&Bookmark) -> bool) -> bool {
        let guids: Vec<String> = self.items.iter().filter(|b| gone(b)).map(|b| b.guid.clone()).collect();
        for g in &guids {
            self.forget(g);
        }
        self.items.retain(|b| !gone(b));
        !guids.is_empty()
    }

    /// Change title and URL. Fails (false) if the id is unknown, the URL is
    /// empty, or the new URL is already used by another bookmark.
    pub fn update(&mut self, id: u64, title: &str, url: &str) -> bool {
        let url = url.trim();
        if url.is_empty() || self.items.iter().any(|b| b.url == url && b.id != id) {
            return false;
        }
        let Some(b) = self.items.iter_mut().find(|b| b.id == id) else {
            return false;
        };
        if b.url != url {
            b.favicon = None;
        }
        b.url = url.to_string();
        b.title = if title.trim().is_empty() {
            url.to_string()
        } else {
            title.trim().to_string()
        };
        b.modified = now_ms();
        let b = b.clone();
        self.write_item(&b);
        true
    }

    /// Update the favicon for bookmarks of `url`. Returns true if changed.
    pub fn set_favicon(&mut self, url: &str, favicon: Option<&str>) -> bool {
        let Some(f) = favicon else { return false };
        let changed: Vec<String> = self
            .items
            .iter_mut()
            .filter(|b| b.url == url && b.favicon.as_deref() != Some(f))
            .map(|b| {
                b.favicon = Some(f.to_string());
                b.guid.clone()
            })
            .collect();
        for g in &changed {
            if let Some(m) = self.item_map(g) {
                let _ = self.doc.am.put(&m, "favicon", f);
            }
        }
        !changed.is_empty()
    }

    /// Move bookmark `id` to position `index` (clamped).
    pub fn move_to(&mut self, id: u64, index: usize) -> bool {
        let Some(from) = self.items.iter().position(|b| b.id == id) else {
            return false;
        };
        let item = self.items.remove(from);
        let index = index.min(self.items.len());
        let guid = item.guid.clone();
        self.items.insert(index, item);
        if from == index {
            return false;
        }
        // In the document: out of the order list, then in before the bookmark that now
        // follows it (or at the end).
        self.unlist(&guid);
        let order = self.doc.root("order");
        let next = self.items.get(index + 1).map(|b| b.guid.clone());
        let list = self.doc.strings(&order);
        let at = next
            .and_then(|n| list.iter().position(|g| *g == n))
            .unwrap_or(list.len());
        let _ = self.doc.am.insert(&order, at, guid.as_str());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn migration_keeps_every_field_and_the_order() {
        let dir = TempDir::new("bm-migrate");
        let s = Storage::on_disk(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(
            dir.0.join(BOOKMARKS_FILE),
            r#"{"items":[
                {"id":3,"title":"t","url":"https://u/","created":9},
                {"id":5,"title":"B","url":"https://b/","favicon":"data:x","created":1,"guid":"g5","modified":4}
            ],"next_id":6}"#,
        )
        .unwrap();
        let old = Bookmarks::load(&s);
        assert_eq!(old.items()[0].guid.len(), 32);
        assert_eq!((old.items()[0].id, old.items()[0].modified), (3, 9));
        assert_eq!(old.items()[1], Bookmark {
            id: 5, title: "B".into(), url: "https://b/".into(), favicon: Some("data:x".into()),
            created: 1, guid: "g5".into(), modified: 4,
        });
        // Backed up, and loaded from the document from now on (the same items).
        assert!(dir.0.join("bookmarks.json.pre-sync").is_file());
        assert!(!dir.0.join(BOOKMARKS_FILE).exists());
        let again = Bookmarks::load(&s);
        let strip = |b: &Bookmarks| b.items().iter().map(|i| (i.guid.clone(), i.title.clone(), i.url.clone(), i.favicon.clone(), i.created, i.modified)).collect::<Vec<_>>();
        assert_eq!(strip(&again), strip(&old));
    }

    #[test]
    fn add_and_dedupe() {
        let mut b = Bookmarks::default();
        let a = b.add("A", "https://a.com/", None, 1);
        let c = b.add("C", "https://c.com/", Some("https://c.com/f.ico"), 2);
        assert_ne!(a, c);
        assert_eq!(b.add("again", "https://a.com/", None, 3), a);
        assert_eq!(b.len(), 2);
        assert!(b.is_bookmarked("https://a.com/"));
        assert!(!b.is_bookmarked("https://x.com/"));
        assert_eq!(
            b.get(c).unwrap().favicon.as_deref(),
            Some("https://c.com/f.ico")
        );
    }

    #[test]
    fn empty_title_falls_back_to_url() {
        let mut b = Bookmarks::default();
        let id = b.add("  ", "https://a.com/", None, 1);
        assert_eq!(b.get(id).unwrap().title, "https://a.com/");
    }

    #[test]
    fn remove_by_id_and_url() {
        let mut b = Bookmarks::default();
        let a = b.add("A", "https://a.com/", None, 1);
        b.add("B", "https://b.com/", None, 1);
        assert!(b.remove(a));
        assert!(!b.remove(a));
        assert!(b.remove_url("https://b.com/"));
        assert!(b.is_empty());
    }

    #[test]
    fn update_validates() {
        let mut b = Bookmarks::default();
        let a = b.add("A", "https://a.com/", Some("f"), 1);
        let c = b.add("C", "https://c.com/", None, 1);
        assert!(b.update(a, "New", "https://a2.com/"));
        assert_eq!(b.get(a).unwrap().title, "New");
        assert_eq!(
            b.get(a).unwrap().favicon,
            None,
            "favicon reset on URL change"
        );
        assert!(
            !b.update(a, "x", "https://c.com/"),
            "duplicate URL rejected"
        );
        assert!(!b.update(a, "x", "  "), "empty URL rejected");
        assert!(!b.update(999, "x", "https://z.com/"));
        assert!(b.update(c, "", "https://c.com/"));
        assert_eq!(b.get(c).unwrap().title, "https://c.com/");
    }

    #[test]
    fn reorder() {
        let mut b = Bookmarks::default();
        let a = b.add("A", "https://a.com/", None, 1);
        b.add("B", "https://b.com/", None, 1);
        b.add("C", "https://c.com/", None, 1);
        assert!(b.move_to(a, 2));
        let order: Vec<_> = b.items().iter().map(|x| x.title.as_str()).collect();
        assert_eq!(order, vec!["B", "C", "A"]);
        assert!(b.move_to(a, 0));
        assert!(!b.move_to(a, 0));
        assert!(!b.move_to(42, 0));
        assert!(b.move_to(a, 100));
        assert_eq!(b.items().last().unwrap().id, a);
    }

    #[test]
    fn favicon_update() {
        let mut b = Bookmarks::default();
        b.add("A", "https://a.com/", None, 1);
        assert!(b.set_favicon("https://a.com/", Some("https://a.com/f.ico")));
        assert!(!b.set_favicon("https://a.com/", Some("https://a.com/f.ico")));
        assert!(!b.set_favicon("https://a.com/", None), "None never clears");
    }

    #[test]
    fn persistence_and_id_repair() {
        let t = TempDir::new("bookmarks");
        let st = Storage::on_disk(&t.0);
        let mut b = Bookmarks::load(&st);
        b.add("A", "https://a.com/", None, 1);
        b.add("B", "https://b.com/", None, 2);
        b.save(&st);
        let mut l = Bookmarks::load(&st);
        assert_eq!(l.len(), 2);
        assert_eq!(l.items()[1].title, "B");
        let id = l.add("C", "https://c.com/", None, 3);
        assert_eq!(id, 3);
        l.move_to(id, 0);
        l.save(&st);
        let order: Vec<_> = Bookmarks::load(&st).items().iter().map(|x| x.title.clone()).collect();
        assert_eq!(order, ["C", "A", "B"]);

        let t = TempDir::new("bookmarks-repair");
        let st = Storage::on_disk(&t.0);
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::write(
            t.0.join(BOOKMARKS_FILE),
            br#"{"items":[{"id":7,"title":"x","url":"https://x/"}],"next_id":1}"#,
        )
        .unwrap();
        let mut r = Bookmarks::load(&st);
        assert_eq!(r.add("y", "https://y/", None, 1), 8);
    }

    #[test]
    fn import_skips_known_addresses() {
        use crate::bookmark_html::Imported;
        let mut b = Bookmarks::default();
        b.add("Old", "https://a.test/", None, 1);
        let file = vec![
            Imported {
                title: "A again".into(),
                url: "https://a.test/".into(),
                added_ms: None,
                icon: None,
            },
            Imported {
                title: "B".into(),
                url: "https://b.test/".into(),
                added_ms: Some(5_000),
                icon: Some("data:image/png;base64,QQ==".into()),
            },
        ];
        assert_eq!(b.import(&file, 99), 1);
        assert_eq!(b.len(), 2);
        let new = b.find_by_url("https://b.test/").unwrap();
        assert_eq!((new.title.as_str(), new.created), ("B", 5_000));
        assert_eq!(new.favicon.as_deref(), Some("data:image/png;base64,QQ=="));
        assert_eq!(b.find_by_url("https://a.test/").unwrap().title, "Old");
        assert_eq!(b.import(&file, 99), 0);
    }
}
