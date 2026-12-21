// SPDX-License-Identifier: GPL-3.0-or-later
//! "Save page as" helpers: file names derived from the page title, and the bookkeeping that lets
//! the download hook keep the path the user picked in the Save As dialog.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

/// How long a Save As dialog may stay open before its pending mark is dropped.
pub const PENDING_TTL: Duration = Duration::from_mins(10);

/// Tabs that showed a Save As dialog. Saving a PDF (or any non-HTML file) runs as a download;
/// the download hook asks here whether to keep the user's chosen path instead of picking one in
/// the download folder.
#[derive(Debug)]
pub struct PendingSaves<K> {
    marks: HashMap<K, Instant>,
}

impl<K: Eq + Hash> Default for PendingSaves<K> {
    fn default() -> Self {
        Self {
            marks: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash> PendingSaves<K> {
    /// A Save As dialog opened for `key`.
    pub fn mark(&mut self, key: K, now: Instant) {
        self.marks.insert(key, now);
    }

    /// The dialog for `key` closed without saving.
    pub fn clear(&mut self, key: &K) {
        self.marks.remove(key);
    }

    /// A download started in `key`: true (and the mark is used up) when it comes from Save As.
    pub fn take(&mut self, key: &K, now: Instant) -> bool {
        self.marks
            .retain(|_, at| now.duration_since(*at) < PENDING_TTL);
        self.marks.remove(key).is_some()
    }
}

/// Characters Windows does not allow in file names.
const BAD: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Names Windows reserves (case-insensitive, with or without extension).
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Longest base name (without extension) we produce.
const MAX_BASE: usize = 120;

/// A safe file name for saving a page with this title: `.html` for web pages, `.pdf` for PDFs.
pub fn file_name(title: &str, pdf: bool) -> String {
    let ext = if pdf { "pdf" } else { "html" };
    let mut base: String = title
        .chars()
        .map(|c| {
            if BAD.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    base = base.split_whitespace().collect::<Vec<_>>().join(" ");
    // A PDF title often already ends in ".pdf".
    if let Some(stripped) = base
        .strip_suffix(&format!(".{ext}"))
        .or_else(|| base.strip_suffix(&format!(".{}", ext.to_uppercase())))
    {
        base = stripped.to_string();
    }
    if base.chars().count() > MAX_BASE {
        base = base.chars().take(MAX_BASE).collect();
    }
    let base = base.trim_end_matches(['.', ' ']).trim_start();
    let base = if base.is_empty() { "page" } else { base };
    let upper = base.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    if RESERVED.contains(&stem) {
        format!("_{base}.{ext}")
    } else {
        format!("{base}.{ext}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_saves_are_used_once() {
        let t0 = Instant::now();
        let mut p = PendingSaves::default();
        assert!(!p.take(&1, t0));
        p.mark(1, t0);
        assert!(!p.take(&2, t0));
        assert!(p.take(&1, t0 + Duration::from_secs(5)));
        assert!(!p.take(&1, t0 + Duration::from_secs(6)));
    }

    #[test]
    fn pending_saves_expire_and_clear() {
        let t0 = Instant::now();
        let mut p = PendingSaves::default();
        p.mark(1, t0);
        assert!(!p.take(&1, t0 + PENDING_TTL));
        p.mark(2, t0);
        p.clear(&2);
        assert!(!p.take(&2, t0));
    }

    #[test]
    fn plain_titles() {
        assert_eq!(file_name("Example Domain", false), "Example Domain.html");
        assert_eq!(file_name("Report", true), "Report.pdf");
    }

    #[test]
    fn bad_characters_replaced() {
        assert_eq!(file_name("a/b:c*d?", false), "a_b_c_d_.html");
        assert_eq!(file_name("tab\there", false), "tab_here.html");
    }

    #[test]
    fn whitespace_collapsed_and_trailing_dots_removed() {
        assert_eq!(file_name("  many   spaces  ", false), "many spaces.html");
        assert_eq!(file_name("ends with dots...", false), "ends with dots.html");
    }

    #[test]
    fn empty_and_reserved() {
        assert_eq!(file_name("", false), "page.html");
        assert_eq!(file_name("...", true), "page.pdf");
        assert_eq!(file_name("con", false), "_con.html");
        assert_eq!(file_name("LPT1.txt", false), "_LPT1.txt.html");
    }

    #[test]
    fn pdf_extension_not_doubled() {
        assert_eq!(file_name("manual.pdf", true), "manual.pdf");
        assert_eq!(file_name("MANUAL.PDF", true), "MANUAL.pdf");
        assert_eq!(file_name("page.html", false), "page.html");
    }

    #[test]
    fn long_titles_truncated() {
        let long = "x".repeat(500);
        let name = file_name(&long, false);
        assert_eq!(name.len(), MAX_BASE + ".html".len());
    }
}
