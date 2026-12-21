// SPDX-License-Identifier: GPL-3.0-or-later
//! Reader view: the article of a page in a clean, adjustable layout (ui/reader.js does
//! the finding and showing; this keeps the user's preferences and builds the script).

use serde::{Deserialize, Serialize};

const READER_JS: &str = include_str!("../ui/reader.js");

pub const MIN_SIZE: u8 = 14;
pub const MAX_SIZE: u8 = 32;
const THEMES: [&str; 4] = ["auto", "light", "sepia", "dark"];
const FONTS: [&str; 2] = ["serif", "sans"];

/// Text size (px), colors and font of the reader view, kept in the settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderPrefs {
    pub size: u8,
    /// "auto" (follow the system), "light", "sepia" or "dark".
    pub theme: String,
    /// "serif" or "sans".
    pub font: String,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        ReaderPrefs {
            size: 19,
            theme: "auto".into(),
            font: "serif".into(),
        }
    }
}

impl ReaderPrefs {
    /// Preferences from a page message, with anything out of range replaced.
    pub fn from_page(size: i64, theme: &str, font: &str) -> ReaderPrefs {
        let d = ReaderPrefs::default();
        ReaderPrefs {
            size: size.clamp(MIN_SIZE.into(), MAX_SIZE.into()) as u8,
            theme: if THEMES.contains(&theme) {
                theme.into()
            } else {
                d.theme
            },
            font: if FONTS.contains(&font) {
                font.into()
            } else {
                d.font
            },
        }
    }
}

/// Script that opens the reader view in a page (or closes it when open).
pub fn toggle_script(token: &str, prefs: &ReaderPrefs) -> String {
    let p = ReaderPrefs::from_page(prefs.size.into(), &prefs.theme, &prefs.font);
    let json = serde_json::to_string(&p).unwrap_or_else(|_| "null".into());
    crate::design_tokens::inline(READER_JS)
        .replace(
            "\"__RB_TOKEN__\"",
            &serde_json::to_string(token).unwrap_or_default(),
        )
        .replace("__RB_PREFS__", &json)
}

/// Script that closes the reader view if it is open.
pub const CLOSE_SCRIPT: &str = "window.__ferrixReader&&window.__ferrixReader.close()";

/// Reader view is offered on web pages only (not on Ferrix's own pages or files).
pub fn available_for(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && !crate::url_util::is_internal(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_from_page_are_clamped() {
        let p = ReaderPrefs::from_page(99, "sepia", "sans");
        assert_eq!(
            (p.size, p.theme.as_str(), p.font.as_str()),
            (32, "sepia", "sans")
        );
        let p = ReaderPrefs::from_page(-5, "neon", "<b>");
        assert_eq!(
            (p.size, p.theme.as_str(), p.font.as_str()),
            (14, "auto", "serif")
        );
        assert_eq!(ReaderPrefs::from_page(20, "dark", "serif").size, 20);
    }

    #[test]
    fn script_gets_token_and_prefs() {
        let js = toggle_script("t\"ok", &ReaderPrefs::default());
        assert!(js.contains(r#"("t\"ok", {"size":19,"theme":"auto","font":"serif"})"#));
        assert!(!js.contains("__RB_TOKEN__"));
        assert!(!js.contains("__RB_PREFS__"));
    }

    #[test]
    fn only_web_pages() {
        assert!(available_for("https://example.com/a"));
        assert!(available_for("http://x.test/"));
        assert!(!available_for("ferrix://settings"));
        assert!(!available_for("http://ferrix.newtab/"));
        assert!(!available_for("file:///C:/a.html"));
    }
}
