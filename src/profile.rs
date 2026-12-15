//! A browsing profile: storage plus the user data stores. The normal profile
//! is disk-backed; the private profile is memory-only.

use crate::history::History;
use crate::settings::Settings;
use crate::storage::Storage;

pub struct Profile {
    pub storage: Storage,
    pub settings: Settings,
    pub history: History,
    /// Stores changed since the last flush.
    pub history_dirty: bool,
}

impl Profile {
    pub fn load(storage: Storage) -> Profile {
        let settings = Settings::load(&storage);
        let history = History::load(&storage);
        Profile {
            storage,
            settings,
            history,
            history_dirty: false,
        }
    }

    /// A memory-only profile seeded from `base` (settings are copied).
    pub fn private_from(base: &Profile) -> Profile {
        Profile {
            storage: Storage::memory(),
            settings: base.settings.clone(),
            history: History::default(),
            history_dirty: false,
        }
    }

    pub fn is_private(&self) -> bool {
        self.storage.is_memory()
    }

    pub fn is_dirty(&self) -> bool {
        self.history_dirty
    }

    /// Write changed stores to disk (no-op for memory-only storage).
    pub fn flush(&mut self) {
        if self.history_dirty {
            self.history.save(&self.storage);
            self.history_dirty = false;
        }
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.storage);
    }
}
