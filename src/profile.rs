// SPDX-License-Identifier: GPL-3.0-or-later
//! A browsing profile: storage plus the user data stores. The normal profile
//! is disk-backed; the private profile is memory-only.

use crate::bookmarks::Bookmarks;
use crate::downloads::Downloads;
use crate::history::History;
use crate::permissions::Permissions;
use crate::settings::Settings;
use crate::storage::Storage;

pub struct Profile {
    pub storage: Storage,
    pub settings: Settings,
    pub history: History,
    pub bookmarks: Bookmarks,
    pub downloads: Downloads,
    /// Site permission decisions.
    pub permissions: Permissions,
    pub downloads_dirty: bool,
    /// A download happened this session (shows the toolbar button).
    pub downloads_seen: bool,
    /// Stores changed since the last flush.
    pub history_dirty: bool,
}

impl Profile {
    pub fn load(storage: Storage) -> Profile {
        let settings = Settings::load(&storage);
        let history = History::load(&storage);
        let bookmarks = Bookmarks::load(&storage);
        let downloads = Downloads::load(&storage);
        let permissions = Permissions::load(&storage);
        Profile {
            permissions,
            downloads,
            downloads_dirty: false,
            downloads_seen: false,
            storage,
            settings,
            history,
            bookmarks,
            history_dirty: false,
        }
    }

    /// A memory-only profile seeded from `base` (settings are copied).
    pub fn private_from(base: &Profile) -> Profile {
        Profile {
            storage: Storage::memory(),
            settings: base.settings.clone(),
            history: History::default(),
            // Private windows see the user's bookmarks; changes stay in memory.
            bookmarks: base.bookmarks.clone(),
            downloads: Downloads::default(),
            permissions: base.permissions.blocks_only(),
            downloads_dirty: false,
            downloads_seen: false,
            history_dirty: false,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.history_dirty || self.downloads_dirty
    }

    /// Write changed stores to disk (no-op for memory-only storage). Returns the history's new
    /// changes by document (for device sync).
    pub fn flush(&mut self) -> Vec<(String, Vec<u8>)> {
        let mut history = Vec::new();
        if self.history_dirty {
            history = self.history.save(&self.storage);
            self.history_dirty = false;
        }
        if self.downloads_dirty {
            self.downloads.save(&self.storage);
            self.downloads_dirty = false;
        }
        history
    }

    /// Saves the bookmarks; returns their new changes (for device sync).
    pub fn save_bookmarks(&mut self) -> Vec<u8> {
        self.bookmarks.save(&self.storage)
    }

    pub fn save_permissions(&self) {
        self.permissions.save(&self.storage);
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.storage);
    }
}
