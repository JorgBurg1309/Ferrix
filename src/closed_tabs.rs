// SPDX-License-Identifier: GPL-3.0-or-later
//! Recently closed tabs (for Ctrl+Shift+T and the "Recently closed" lists).
//! Kept in memory only; private-window tabs are kept apart and dropped with the
//! private session.

use serde::Serialize;

const MAX: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedTab {
    pub id: u64,
    #[serde(skip)]
    pub private: bool,
    /// Real URL (internal pages as `http://ferrix.x/`).
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    /// Position the tab had in its window.
    #[serde(skip)]
    pub index: usize,
    pub closed_at: i64,
}

#[derive(Debug, Default)]
pub struct ClosedTabs {
    items: Vec<ClosedTab>,
    next_id: u64,
}

impl ClosedTabs {
    /// Remember a closed tab (oldest entries are dropped beyond 50).
    pub fn push(
        &mut self,
        private: bool,
        url: &str,
        title: &str,
        favicon: Option<String>,
        index: usize,
        now: i64,
    ) {
        self.next_id += 1;
        self.items.push(ClosedTab {
            id: self.next_id,
            private,
            url: url.to_string(),
            title: title.to_string(),
            favicon,
            index,
            closed_at: now,
        });
        if self.items.len() > MAX {
            self.items.remove(0);
        }
    }

    /// Take the most recently closed tab of a session kind.
    pub fn pop_latest(&mut self, private: bool) -> Option<ClosedTab> {
        let pos = self.items.iter().rposition(|t| t.private == private)?;
        Some(self.items.remove(pos))
    }

    /// Take a specific entry (clicked in a list).
    pub fn take(&mut self, id: u64, private: bool) -> Option<ClosedTab> {
        let pos = self
            .items
            .iter()
            .position(|t| t.id == id && t.private == private)?;
        Some(self.items.remove(pos))
    }

    /// The `n` most recently closed tabs of a session kind, newest first.
    pub fn recent(&self, private: bool, n: usize) -> Vec<&ClosedTab> {
        self.items
            .iter()
            .rev()
            .filter(|t| t.private == private)
            .take(n)
            .collect()
    }

    /// Forget all entries of a session kind.
    pub fn clear(&mut self, private: bool) {
        self.items.retain(|t| t.private != private);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_per_session_kind() {
        let mut c = ClosedTabs::default();
        c.push(false, "https://a/", "A", None, 0, 1);
        c.push(true, "https://p/", "P", None, 0, 2);
        c.push(false, "https://b/", "B", None, 3, 3);
        let r: Vec<_> = c
            .recent(false, 10)
            .iter()
            .map(|t| t.title.clone())
            .collect();
        assert_eq!(r, ["B", "A"]);
        assert_eq!(c.recent(true, 10).len(), 1);
        let b = c.pop_latest(false).unwrap();
        assert_eq!((b.title.as_str(), b.index), ("B", 3));
        assert_eq!(c.pop_latest(false).unwrap().title, "A");
        assert!(c.pop_latest(false).is_none());
        assert_eq!(c.pop_latest(true).unwrap().title, "P");
    }

    #[test]
    fn take_by_id_and_clear() {
        let mut c = ClosedTabs::default();
        c.push(false, "https://a/", "A", None, 0, 1);
        c.push(false, "https://b/", "B", None, 1, 2);
        let id = c.recent(false, 10)[1].id; // A
        assert!(c.take(id, true).is_none(), "wrong session kind");
        assert_eq!(c.take(id, false).unwrap().title, "A");
        c.push(true, "https://p/", "P", None, 0, 3);
        c.clear(false);
        assert!(c.recent(false, 10).is_empty());
        assert_eq!(c.recent(true, 10).len(), 1);
    }

    #[test]
    fn capped() {
        let mut c = ClosedTabs::default();
        for i in 0..60 {
            c.push(false, &format!("https://{i}/"), "", None, 0, i);
        }
        assert_eq!(c.recent(false, 100).len(), MAX);
        assert_eq!(c.recent(false, 1)[0].url, "https://59/");
    }
}
