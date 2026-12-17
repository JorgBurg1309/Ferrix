//! Bookmarks: a flat, ordered list (the bookmarks bar shows them in order).

use crate::storage::{Storage, Tombstone, bury, new_guid, now_ms};
use serde::{Deserialize, Serialize};

pub const BOOKMARKS_FILE: &str = "bookmarks.json";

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
    /// Last change of title or URL (ms), for merging edits from other devices.
    #[serde(default)]
    pub modified: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmarks {
    items: Vec<Bookmark>,
    next_id: u64,
    #[serde(default)]
    deleted: Vec<Tombstone>,
}

impl Default for Bookmarks {
    fn default() -> Self {
        Bookmarks {
            items: Vec::new(),
            next_id: 1,
            deleted: Vec::new(),
        }
    }
}

impl Bookmarks {
    pub fn load(storage: &Storage) -> Bookmarks {
        let mut b: Bookmarks = storage.load(BOOKMARKS_FILE);
        // Repair next_id if the file was edited by hand.
        let max = b.items.iter().map(|i| i.id).max().unwrap_or(0);
        b.next_id = b.next_id.max(max + 1);
        for item in b.items.iter_mut().filter(|i| i.guid.is_empty()) {
            item.guid = new_guid();
            item.modified = item.created;
        }
        b
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(BOOKMARKS_FILE, self) {
            eprintln!("[bookmarks] save failed: {e}");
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
        self.items.push(Bookmark {
            id,
            title,
            url: url.to_string(),
            favicon: favicon.map(str::to_string),
            created: now,
            guid: new_guid(),
            modified: now,
        });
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
                && let Some(item) = self.items.iter_mut().find(|i| i.id == id)
            {
                item.created = added_ms;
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
        let now = now_ms();
        let before = self.items.len();
        for b in self.items.iter().filter(|b| gone(b)) {
            bury(&mut self.deleted, b.guid.clone(), now);
        }
        self.items.retain(|b| !gone(b));
        before != self.items.len()
    }

    /// Deleted bookmarks (by guid), for a later sync.
    pub fn deleted(&self) -> &[Tombstone] {
        &self.deleted
    }

    /// Change title and URL. Fails (false) if the id is unknown, the URL is
    /// empty, or the new URL is already used by another bookmark.
    pub fn update(&mut self, id: u64, title: &str, url: &str) -> bool {
        let url = url.trim();
        if url.is_empty() || self.items.iter().any(|b| b.url == url && b.id != id) {
            return false;
        }
        match self.items.iter_mut().find(|b| b.id == id) {
            Some(b) => {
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
                true
            }
            None => false,
        }
    }

    /// Update the favicon for bookmarks of `url`. Returns true if changed.
    pub fn set_favicon(&mut self, url: &str, favicon: Option<&str>) -> bool {
        let mut changed = false;
        for b in self.items.iter_mut().filter(|b| b.url == url) {
            if favicon.is_some() && b.favicon.as_deref() != favicon {
                b.favicon = favicon.map(str::to_string);
                changed = true;
            }
        }
        changed
    }

    /// Move bookmark `id` to position `index` (clamped).
    pub fn move_to(&mut self, id: u64, index: usize) -> bool {
        let Some(from) = self.items.iter().position(|b| b.id == id) else {
            return false;
        };
        let item = self.items.remove(from);
        let index = index.min(self.items.len());
        self.items.insert(index, item);
        from != index
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn sync_identity_and_tombstones() {
        let mut b = Bookmarks::default();
        let a = b.add("A", "https://a.test/", None, 5);
        b.add("B", "https://b.test/", None, 6);
        let guid = b.get(a).unwrap().guid.clone();
        assert_eq!(guid.len(), 32);
        assert_ne!(guid, b.items()[1].guid);
        assert!(b.remove(a));
        assert_eq!(b.deleted().len(), 1);
        assert_eq!(b.deleted()[0].id, guid);
        // Files from before sync ids get them on load.
        let dir = TempDir::new("bm-guid");
        let s = Storage::on_disk(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(
            dir.0.join(BOOKMARKS_FILE),
            r#"{"items":[{"id":3,"title":"t","url":"u","created":9}],"next_id":4}"#,
        )
        .unwrap();
        let loaded = Bookmarks::load(&s);
        assert_eq!(loaded.items()[0].guid.len(), 32);
        assert_eq!(loaded.items()[0].modified, 9);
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
