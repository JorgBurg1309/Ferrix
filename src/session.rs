// SPDX-License-Identifier: GPL-3.0-or-later
//! Session snapshot (open windows and their tabs) for "continue where you left off".

use crate::storage::Storage;
use crate::tab_groups::{GroupId, TabGroup};
use crate::url_util;
use serde::{Deserialize, Serialize};

pub const SESSION_FILE: &str = "session.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionWindow {
    pub tabs: Vec<String>,
    #[serde(default)]
    pub active: usize,
    /// Outer position and size in logical px: `[x, y, width, height]`.
    #[serde(default)]
    pub bounds: Option<[f64; 4]>,
    #[serde(default)]
    pub maximized: bool,
    /// How many of the leading tabs are pinned.
    #[serde(default)]
    pub pinned: usize,
    /// Tab groups, and the group of each tab (same length as `tabs`).
    #[serde(default)]
    pub groups: Vec<TabGroup>,
    #[serde(default)]
    pub tab_groups: Vec<Option<GroupId>>,
}

impl SessionWindow {
    /// Bounds that are safe to restore: a sane size, and at least partly on a screen
    /// (`screens`: logical `[x, y, w, h]` of each monitor).
    pub fn usable_bounds(&self, screens: &[[f64; 4]]) -> Option<[f64; 4]> {
        let [x, y, w, h] = self.bounds?;
        if !(w >= 300.0 && h >= 200.0 && w < 20000.0 && h < 20000.0) {
            return None;
        }
        // The top strip (title bar) must overlap some monitor by at least 100x30 px.
        let visible = screens.iter().any(|[sx, sy, sw, sh]| {
            let ox = (x + w).min(sx + sw) - x.max(*sx);
            let oy = (y + 30.0).min(sy + sh) - y.max(*sy);
            ox >= 100.0 && oy >= 30.0
        });
        visible.then_some([x, y, w, h])
    }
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
    /// `pinned`: number of leading pinned tabs in `urls`; `groups`: the group of each tab
    /// (may be empty when there are no groups).
    pub fn push_window(
        &mut self,
        urls: &[String],
        active: usize,
        pinned: usize,
        groups: &[Option<GroupId>],
    ) -> Option<&mut SessionWindow> {
        let mut tabs = Vec::new();
        let mut tab_groups = Vec::new();
        let mut new_active = 0;
        let mut new_pinned = 0;
        for (i, u) in urls.iter().enumerate() {
            if Self::restorable(u) {
                if i == active {
                    new_active = tabs.len();
                }
                if i < pinned {
                    new_pinned += 1;
                }
                tabs.push(u.clone());
                tab_groups.push(groups.get(i).copied().flatten());
            } else if i == active {
                new_active = tabs.len().saturating_sub(1);
            }
        }
        if tabs.is_empty() {
            return None;
        }
        self.windows.push(SessionWindow {
            tabs,
            active: new_active,
            pinned: new_pinned,
            tab_groups: if tab_groups.iter().any(Option::is_some) {
                tab_groups
            } else {
                Vec::new()
            },
            ..Default::default()
        });
        self.windows.last_mut()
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
                "http://ferrix.history/".into(),
                "https://b.com/".into(),
            ],
            3,
            2,
            &[None, None, Some(4), Some(4)],
        );
        assert_eq!(s.windows[0].tab_groups, vec![None, Some(4), Some(4)]);
        assert_eq!(s.windows[0].tabs.len(), 3);
        assert_eq!(
            s.windows[0].pinned, 1,
            "the unrestorable pinned tab is dropped"
        );
        assert_eq!(s.windows[0].active, 2);
        s.push_window(&["about:blank".into()], 0, 0, &[]);
        assert_eq!(s.windows.len(), 1, "empty windows are skipped");
        let mut t = Session::default();
        t.push_window(
            &["https://a.com/".into(), "data:text/html,x".into()],
            1,
            0,
            &[],
        );
        assert!(t.windows[0].tab_groups.is_empty());
        assert_eq!(t.windows[0].active, 0);
    }

    #[test]
    fn restores_only_visible_bounds() {
        let screens = [[0.0, 0.0, 1920.0, 1080.0]];
        let w = |b: [f64; 4]| SessionWindow {
            bounds: Some(b),
            ..Default::default()
        };
        assert!(
            w([100.0, 100.0, 1200.0, 800.0])
                .usable_bounds(&screens)
                .is_some()
        );
        // off screen (monitor unplugged)
        assert!(
            w([3000.0, 100.0, 1200.0, 800.0])
                .usable_bounds(&screens)
                .is_none()
        );
        // title bar above the screen
        assert!(
            w([100.0, -500.0, 1200.0, 800.0])
                .usable_bounds(&screens)
                .is_none()
        );
        // tiny or missing
        assert!(
            w([100.0, 100.0, 50.0, 50.0])
                .usable_bounds(&screens)
                .is_none()
        );
        assert!(SessionWindow::default().usable_bounds(&screens).is_none());
    }

    #[test]
    fn persistence() {
        let d = TempDir::new("session");
        let st = Storage::on_disk(&d.0);
        assert!(Session::load(&st).is_empty());
        let mut s = Session::default();
        s.push_window(
            &["https://a.com/".into(), "https://b.com/".into()],
            1,
            1,
            &[],
        );
        let w = s
            .push_window(&["https://c.com/".into()], 0, 0, &[])
            .unwrap();
        w.bounds = Some([10.0, 20.0, 800.0, 600.0]);
        w.maximized = true;
        s.save(&st);
        assert_eq!(Session::load(&st), s);
        assert!(!s.is_empty());
    }
}
