//! A browsing profile: storage plus the user data stores. The normal profile
//! is disk-backed; the private profile is memory-only.

use crate::settings::Settings;
use crate::storage::Storage;

pub struct Profile {
    pub storage: Storage,
    pub settings: Settings,
}

impl Profile {
    pub fn load(storage: Storage) -> Profile {
        let settings = Settings::load(&storage);
        Profile { storage, settings }
    }

    /// A memory-only profile seeded from `base` (settings are copied).
    pub fn private_from(base: &Profile) -> Profile {
        Profile {
            storage: Storage::memory(),
            settings: base.settings.clone(),
        }
    }

    pub fn is_private(&self) -> bool {
        self.storage.is_memory()
    }
}
