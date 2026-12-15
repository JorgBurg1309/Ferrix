//! Session snapshot (open windows and their tabs) for "continue where you left off".

use crate::storage::Storage;
use crate::url_util;
use serde::{Deserialize, Serialize};

pub const SESSION_FILE: &str = "session.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionWindow {
    pub tabs: Vec<String>,
    #[serde(default)]
    pub active: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub windows: Vec<SessionWindow>,
}

impl Session {
    pub fn load(storage: &Storage) -> Session {
        storage.load(SESSION_FILE)
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(SESSION_FILE, self) {
            eprintln!("[session] save failed: {e}");
        }
    }

    /// Add a window; tabs that can't be restored (about:blank, data:, empty) are dropped.
    /// Windows with no restorable tabs are skipped.
    pub fn push_window(&mut self, urls: &[String], active: usize) {
        let mut tabs = Vec::new();
        let mut new_active = 0;
        for (i, u) in urls.iter().enumerate() {
            if Self::restorable(u) {
                if i == active {
                    new_active = tabs.len();
                }
                tabs.push(u.clone());
            } else if i == active {
                new_active = tabs.len().saturating_sub(1);
            }
        }
        if !tabs.is_empty() {
            self.windows.push(SessionWindow {
                tabs,
                active: new_active,
            });
        }
    }

    fn restorable(url: &str) -> bool {
        url_util::is_recordable(url) || url_util::is_internal(url)
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.windows.iter().all(|w| w.tabs.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn filters_unrestorable_tabs_and_fixes_active() {
        let mut s = Session::default();
        s.push_window(
            &[
                "https://a.com/".into(),
                "about:blank".into(),
                "http://rustsurf.history/".into(),
                "https://b.com/".into(),
            ],
            3,
        );
        assert_eq!(s.windows[0].tabs.len(), 3);
        assert_eq!(s.windows[0].active, 2);
        s.push_window(&["about:blank".into()], 0);
        assert_eq!(s.windows.len(), 1, "empty windows are skipped");
        let mut t = Session::default();
        t.push_window(&["https://a.com/".into(), "data:text/html,x".into()], 1);
        assert_eq!(t.windows[0].active, 0);
    }

    #[test]
    fn persistence() {
        let d = TempDir::new("session");
        let st = Storage::on_disk(&d.0);
        assert!(Session::load(&st).is_empty());
        let mut s = Session::default();
        s.push_window(&["https://a.com/".into(), "https://b.com/".into()], 1);
        s.push_window(&["https://c.com/".into()], 0);
        s.save(&st);
        assert_eq!(Session::load(&st), s);
        assert!(!s.is_empty());
    }
}
