// SPDX-License-Identifier: GPL-3.0-or-later
//! User settings (homepage, search engine, appearance, ...).

use crate::storage::Storage;
use crate::url_util::{NEW_TAB_URL, SearchEngine};
use serde::{Deserialize, Serialize};

pub const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn id(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn from_id(id: &str) -> Option<Theme> {
        match id {
            "system" => Some(Theme::System),
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub homepage: String,
    pub search_engine: SearchEngine,
    pub show_bookmarks_bar: bool,
    pub theme: Theme,
    pub restore_session: bool,
    /// Load http:// pages over https:// (with a warning page when a site has none).
    pub https_only: bool,
    /// Ask the search engine for suggestions while typing in the address bar.
    pub search_suggestions: bool,
    /// Tabs in a sidebar on the left instead of the tab shelf.
    pub vertical_tabs: bool,
    /// Home button in the command bar (off by default; Alt+Home works either way).
    pub show_home_button: bool,
    /// Download folder; None = the user's Downloads folder.
    pub download_dir: Option<String>,
    /// Sites (see `url_util::site_key`) the user removed from the new tab page.
    pub newtab_hidden: Vec<String>,
    /// Built-in ad and tracker blocker on.
    pub block_ads: bool,
    /// Sites where the blocker is off.
    pub adblock_allowed: Vec<String>,
    /// Sites that may open pop-ups without a click.
    pub popups_allowed: Vec<String>,
    /// Delete cookies and site data when the last (normal) window closes.
    pub clear_on_exit: bool,
    /// Ask sites not to track or sell data ("Do Not Track" and Global Privacy Control).
    pub privacy_signals: bool,
    /// Offer to save passwords and fill them in (the web engine's password manager).
    pub save_passwords: bool,
    /// Fill in addresses and other form data the user typed before.
    pub autofill: bool,
    /// Reader view text size, theme and font.
    pub reader: crate::reader::ReaderPrefs,
    /// Underline misspelled words in text fields.
    pub spell_check: bool,
    /// Installed extensions: engine id -> the folder it was loaded from.
    pub extension_folders: std::collections::BTreeMap<String, String>,
    /// Extensions with a button in the toolbar, in order.
    pub pinned_extensions: Vec<String>,
    /// Memory saver: suspend background tabs after this many minutes unseen (0 = off).
    pub memory_saver_minutes: u32,
    /// The engine new tabs with web pages use (Servo only in builds that have it).
    pub default_engine: crate::engine::EngineKind,
    /// Ferrix's own pages (ferrix://) are drawn by Servo (builds with Servo, normal windows).
    pub servo_internal_pages: bool,
    /// New tab background: "sunset" (the scene) or "plain".
    pub newtab_background: String,
    /// The Sunset scene's waves drift slowly.
    pub newtab_animated: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            homepage: NEW_TAB_URL.to_string(),
            search_engine: SearchEngine::DuckDuckGo,
            show_bookmarks_bar: true,
            theme: Theme::System,
            restore_session: true,
            search_suggestions: true,
            https_only: false,
            vertical_tabs: false,
            show_home_button: false,
            download_dir: None,
            newtab_hidden: Vec::new(),
            block_ads: true,
            adblock_allowed: Vec::new(),
            popups_allowed: Vec::new(),
            privacy_signals: false,
            save_passwords: true,
            autofill: true,
            reader: Default::default(),
            spell_check: true,
            extension_folders: Default::default(),
            pinned_extensions: Vec::new(),
            memory_saver_minutes: crate::memory_saver::DEFAULT_MINUTES,
            default_engine: Default::default(),
            servo_internal_pages: true,
            newtab_background: "sunset".into(),
            newtab_animated: true,
            clear_on_exit: false,
        }
    }
}

impl Settings {
    pub fn load(storage: &Storage) -> Settings {
        storage.load(SETTINGS_FILE)
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(SETTINGS_FILE, self) {
            eprintln!("[settings] save failed: {e}");
        }
    }

    /// Normalize a homepage typed by the user into a loadable URL.
    pub fn set_homepage(&mut self, input: &str) {
        let input = input.trim();
        self.homepage = if input.is_empty() {
            NEW_TAB_URL.to_string()
        } else if input.starts_with("ferrix:") {
            crate::url_util::real_to_display(
                &crate::url_util::resolve_input(input, self.search_engine)
                    .unwrap_or_else(|| NEW_TAB_URL.into()),
            )
        } else {
            crate::url_util::resolve_input(input, self.search_engine)
                .unwrap_or_else(|| NEW_TAB_URL.into())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn defaults() {
        let s = Settings::default();
        assert_eq!(s.homepage, "ferrix://newtab");
        assert_eq!(s.search_engine, SearchEngine::DuckDuckGo);
        assert!(s.show_bookmarks_bar);
        assert!(!s.show_home_button);
    }

    #[test]
    fn persist_round_trip() {
        let t = TempDir::new("settings");
        let st = Storage::on_disk(&t.0);
        let mut s = Settings::load(&st);
        assert_eq!(s, Settings::default());
        s.search_engine = SearchEngine::Ecosia;
        s.set_homepage("example.com");
        s.theme = Theme::Dark;
        s.save(&st);
        let l = Settings::load(&st);
        assert_eq!(l.search_engine, SearchEngine::Ecosia);
        assert_eq!(l.homepage, "https://example.com/");
        assert_eq!(l.theme, Theme::Dark);
    }

    #[test]
    fn google_engine_loads() {
        let t = TempDir::new("settings-google");
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::write(
            t.0.join(SETTINGS_FILE),
            br#"{"search_engine":"google","theme":"dark"}"#,
        )
        .unwrap();
        let s = Settings::load(&Storage::on_disk(&t.0));
        assert_eq!(s.search_engine, SearchEngine::Google);
        assert_eq!(s.theme, Theme::Dark);
    }

    #[test]
    fn partial_json_fills_defaults() {
        let t = TempDir::new("settings-partial");
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::write(t.0.join(SETTINGS_FILE), br#"{"search_engine":"bing"}"#).unwrap();
        let s = Settings::load(&Storage::on_disk(&t.0));
        assert_eq!(s.search_engine, SearchEngine::Bing);
        assert_eq!(s.homepage, "ferrix://newtab");
    }

    #[test]
    fn homepage_normalization() {
        let mut s = Settings::default();
        s.set_homepage("  ");
        assert_eq!(s.homepage, "ferrix://newtab");
        s.set_homepage("ferrix://history");
        assert_eq!(s.homepage, "ferrix://history");
        s.set_homepage("https://rust-lang.org");
        assert_eq!(s.homepage, "https://rust-lang.org/");
        assert_eq!(Theme::from_id("dark"), Some(Theme::Dark));
        assert_eq!(Theme::from_id("x"), None);
        for t in [Theme::System, Theme::Light, Theme::Dark] {
            assert_eq!(Theme::from_id(t.id()), Some(t));
        }
    }
}
