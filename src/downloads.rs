// SPDX-License-Identifier: GPL-3.0-or-later
//! Download list model (newest first) and file-name helpers.

use crate::storage::Storage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DOWNLOADS_FILE: &str = "downloads.json";
pub const MAX_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadState {
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl DownloadState {
    pub fn is_active(self) -> bool {
        matches!(self, DownloadState::InProgress | DownloadState::Paused)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub path: String,
    pub filename: String,
    pub state: DownloadState,
    #[serde(default)]
    pub received_bytes: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    pub started: i64,
    #[serde(default)]
    pub finished: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Downloads {
    items: Vec<Download>,
    next_id: u64,
}

impl Default for Downloads {
    fn default() -> Self {
        Downloads {
            items: Vec::new(),
            next_id: 1,
        }
    }
}

impl Downloads {
    /// Load the list. Downloads that were still running when the browser
    /// exited are marked failed ("Interrupted").
    pub fn load(storage: &Storage) -> Downloads {
        let mut d: Downloads = storage.load(DOWNLOADS_FILE);
        for item in d.items.iter_mut().filter(|i| i.state.is_active()) {
            item.state = DownloadState::Failed;
            item.error = Some("Interrupted".into());
        }
        let max = d.items.iter().map(|i| i.id).max().unwrap_or(0);
        d.next_id = d.next_id.max(max + 1);
        d
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(DOWNLOADS_FILE, self) {
            eprintln!("[downloads] save failed: {e}");
        }
    }

    pub fn items(&self) -> &[Download] {
        &self.items
    }

    pub fn get(&self, id: u64) -> Option<&Download> {
        self.items.iter().find(|d| d.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Download> {
        self.items.iter_mut().find(|d| d.id == id)
    }

    pub fn active_count(&self) -> usize {
        self.items.iter().filter(|d| d.state.is_active()).count()
    }

    /// Register a new download; returns its id.
    pub fn start(&mut self, url: &str, path: &Path, total: Option<u64>, now: i64) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.items.insert(
            0,
            Download {
                id,
                url: url.to_string(),
                path: path.to_string_lossy().into_owned(),
                filename: path
                    .file_name()
                    .map_or_else(|| "download".into(), |f| f.to_string_lossy().into_owned()),
                state: DownloadState::InProgress,
                received_bytes: 0,
                total_bytes: total,
                started: now,
                finished: None,
                error: None,
            },
        );
        // Drop the oldest finished entries beyond the cap.
        while self.items.len() > MAX_ENTRIES {
            match self.items.iter().rposition(|d| !d.state.is_active()) {
                Some(i) => {
                    self.items.remove(i);
                }
                None => break,
            }
        }
        id
    }

    /// Progress for the toolbar button: None when nothing downloads; otherwise the share done of
    /// all running downloads with a known size (0..=1), or -1 when no running one has a size.
    pub fn toolbar_progress(&self) -> Option<f64> {
        let active: Vec<&Download> = self.items.iter().filter(|d| d.state.is_active()).collect();
        if active.is_empty() {
            return None;
        }
        let (done, total) = active
            .iter()
            .filter_map(|d| {
                d.total_bytes
                    .filter(|&t| t > 0)
                    .map(|t| (d.received_bytes.min(t), t))
            })
            .fold((0u64, 0u64), |(a, b), (r, t)| (a + r, b + t));
        Some(if total == 0 {
            -1.0
        } else {
            done as f64 / total as f64
        })
    }

    /// Register a file Ferrix wrote itself (a screenshot) as a finished download.
    pub fn add_completed(&mut self, url: &str, path: &Path, size: u64, now: i64) -> u64 {
        let id = self.start(url, path, Some(size), now);
        self.finish(id, DownloadState::Completed, None, None, now);
        id
    }

    pub fn progress(&mut self, id: u64, received: u64, total: Option<u64>) -> bool {
        match self.get_mut(id) {
            Some(d) if d.state.is_active() => {
                d.received_bytes = received;
                if total.is_some() {
                    d.total_bytes = total;
                }
                true
            }
            _ => false,
        }
    }

    pub fn set_paused(&mut self, id: u64, paused: bool) -> bool {
        match self.get_mut(id) {
            Some(d) if d.state.is_active() => {
                d.state = if paused {
                    DownloadState::Paused
                } else {
                    DownloadState::InProgress
                };
                true
            }
            _ => false,
        }
    }

    /// Mark a download finished with a terminal state.
    pub fn finish(
        &mut self,
        id: u64,
        state: DownloadState,
        path: Option<&Path>,
        error: Option<String>,
        now: i64,
    ) -> bool {
        let Some(d) = self.get_mut(id) else {
            return false;
        };
        d.state = state;
        d.finished = Some(now);
        d.error = error;
        if let Some(p) = path {
            d.path = p.to_string_lossy().into_owned();
            if let Some(f) = p.file_name() {
                d.filename = f.to_string_lossy().into_owned();
            }
        }
        if state == DownloadState::Completed {
            if let Some(t) = d.total_bytes {
                d.received_bytes = d.received_bytes.max(t);
            } else {
                d.total_bytes = Some(d.received_bytes);
            }
        }
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|d| d.id != id || d.state.is_active());
        before != self.items.len()
    }

    /// Remove all finished downloads (active ones stay).
    pub fn clear_finished(&mut self) {
        self.items.retain(|d| d.state.is_active());
    }
}

/// Pick a non-existing path in `dir` for `filename`: `name.ext`,
/// `name (1).ext`, `name (2).ext`, ...
// Counts up until a name is free: it ends at the first one that does not exist.
#[allow(clippy::maybe_infinite_iter)]
pub fn unique_path(dir: &Path, filename: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let filename = sanitize_filename(filename);
    let candidate = dir.join(&filename);
    if !exists(&candidate) {
        return candidate;
    }
    let (stem, ext) = match filename.rfind('.') {
        Some(i) if i > 0 => (&filename[..i], &filename[i..]),
        _ => (filename.as_str(), ""),
    };
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !exists(p))
        .expect("infinite iterator")
}

/// Undo a ` (n)` de-duplication suffix added by WebView2: `a (2).txt` -> `a.txt`.
pub fn strip_dup_suffix(filename: &str) -> String {
    let (stem, ext) = match filename.rfind('.') {
        Some(i) if i > 0 => (&filename[..i], &filename[i..]),
        _ => (filename, ""),
    };
    if let Some(open) = stem.rfind(" (") {
        let inner = &stem[open + 2..];
        if let Some(num) = inner.strip_suffix(')')
            && !num.is_empty()
            && num.chars().all(|c| c.is_ascii_digit())
        {
            return format!("{}{ext}", &stem[..open]);
        }
    }
    filename.to_string()
}

/// Replace characters Windows does not allow in file names.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() {
        "download".into()
    } else {
        cleaned
    }
}

/// Absolute directory path with Windows separators (WebView2 rejects mixed `/` and `\\`).
pub fn normalize_dir(dir: &Path) -> PathBuf {
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(dir)
    };
    let s = abs.to_string_lossy().replace('/', "\\");
    PathBuf::from(s)
}

/// Default download directory: `RB_DOWNLOAD_DIR` (tests) or the user's Downloads folder.
pub fn default_download_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("RB_DOWNLOAD_DIR") {
        return normalize_dir(std::path::Path::new(&d));
    }
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;
    use std::collections::HashSet;

    #[test]
    fn toolbar_progress() {
        let mut d = Downloads::default();
        assert_eq!(d.toolbar_progress(), None);
        let a = d.start("https://x/a", Path::new("C:/dl/a"), Some(100), 1);
        let b = d.start("https://x/b", Path::new("C:/dl/b"), Some(300), 1);
        d.progress(a, 100, None);
        d.progress(b, 0, None);
        assert_eq!(d.toolbar_progress(), Some(0.25));
        // Unknown sizes do not count; paused ones do.
        let c = d.start("https://x/c", Path::new("C:/dl/c"), None, 1);
        d.progress(c, 5000, None);
        d.set_paused(b, true);
        assert_eq!(d.toolbar_progress(), Some(0.25));
        d.finish(a, DownloadState::Completed, None, None, 2);
        d.finish(b, DownloadState::Cancelled, None, None, 2);
        assert_eq!(d.toolbar_progress(), Some(-1.0));
        d.finish(c, DownloadState::Completed, None, None, 3);
        assert_eq!(d.toolbar_progress(), None);
    }

    #[test]
    fn completed_entries() {
        let mut d = Downloads::default();
        let id = d.add_completed("https://x/", Path::new("C:/dl/Screenshot.png"), 42, 7);
        let item = d.get(id).unwrap();
        assert_eq!(item.state, DownloadState::Completed);
        assert_eq!((item.received_bytes, item.total_bytes), (42, Some(42)));
        assert_eq!(item.filename, "Screenshot.png");
        assert_eq!(d.active_count(), 0);
    }

    #[test]
    fn lifecycle() {
        let mut d = Downloads::default();
        let id = d.start("https://x/a.zip", Path::new("C:/dl/a.zip"), Some(100), 1);
        assert_eq!(d.active_count(), 1);
        assert_eq!(d.get(id).unwrap().filename, "a.zip");
        assert!(d.progress(id, 50, None));
        assert_eq!(d.get(id).unwrap().total_bytes, Some(100));
        assert!(d.set_paused(id, true));
        assert_eq!(d.get(id).unwrap().state, DownloadState::Paused);
        assert_eq!(d.active_count(), 1);
        assert!(d.set_paused(id, false));
        assert!(d.finish(id, DownloadState::Completed, None, None, 5));
        let item = d.get(id).unwrap();
        assert_eq!(item.state, DownloadState::Completed);
        assert_eq!(item.received_bytes, 100);
        assert_eq!(item.finished, Some(5));
        assert_eq!(d.active_count(), 0);
        assert!(!d.progress(id, 1, None), "no progress after finishing");
    }

    #[test]
    fn finish_with_new_path_and_unknown_total() {
        let mut d = Downloads::default();
        let id = d.start("https://x/f", Path::new("C:/dl/f"), None, 1);
        d.progress(id, 42, None);
        d.finish(
            id,
            DownloadState::Completed,
            Some(Path::new("C:/dl/f (1)")),
            None,
            2,
        );
        let item = d.get(id).unwrap();
        assert_eq!(item.filename, "f (1)");
        assert_eq!(item.total_bytes, Some(42));
    }

    #[test]
    fn newest_first_and_remove() {
        let mut d = Downloads::default();
        let a = d.start("u1", Path::new("a"), None, 1);
        let b = d.start("u2", Path::new("b"), None, 2);
        assert_eq!(d.items()[0].id, b);
        assert!(!d.remove(a), "active downloads cannot be removed");
        d.finish(a, DownloadState::Failed, None, Some("x".into()), 3);
        assert!(d.remove(a));
        d.finish(b, DownloadState::Cancelled, None, None, 3);
        let c = d.start("u3", Path::new("c"), None, 4);
        d.clear_finished();
        assert_eq!(d.items().len(), 1);
        assert_eq!(d.items()[0].id, c);
    }

    #[test]
    fn load_marks_interrupted() {
        let t = TempDir::new("downloads");
        let st = Storage::on_disk(&t.0);
        let mut d = Downloads::default();
        let a = d.start("u1", Path::new("a"), None, 1);
        let b = d.start("u2", Path::new("b"), None, 1);
        d.finish(b, DownloadState::Completed, None, None, 2);
        d.save(&st);
        let l = Downloads::load(&st);
        assert_eq!(l.get(a).unwrap().state, DownloadState::Failed);
        assert_eq!(l.get(a).unwrap().error.as_deref(), Some("Interrupted"));
        assert_eq!(l.get(b).unwrap().state, DownloadState::Completed);
        let mut l = l;
        assert_eq!(l.start("u3", Path::new("c"), None, 3), 3);
    }

    #[test]
    fn cap_keeps_active() {
        let mut d = Downloads::default();
        for i in 0..MAX_ENTRIES + 5 {
            let id = d.start("u", Path::new("f"), None, i as i64);
            if i > 0 {
                d.finish(id, DownloadState::Completed, None, None, 0);
            }
        }
        assert_eq!(d.items().len(), MAX_ENTRIES);
        assert!(d.get(1).is_some(), "the active first download is kept");
    }

    #[test]
    fn unique_paths() {
        let dir = Path::new("C:/dl");
        let existing: HashSet<PathBuf> = ["a.txt", "a (1).txt", "noext", "archive.tar.gz"]
            .iter()
            .map(|f| dir.join(f))
            .collect();
        let ex = |p: &Path| existing.contains(p);
        assert_eq!(unique_path(dir, "b.txt", ex), dir.join("b.txt"));
        assert_eq!(unique_path(dir, "a.txt", ex), dir.join("a (2).txt"));
        assert_eq!(unique_path(dir, "noext", ex), dir.join("noext (1)"));
        assert_eq!(
            unique_path(dir, "archive.tar.gz", ex),
            dir.join("archive.tar (1).gz")
        );
        assert_eq!(unique_path(dir, ".bashrc", |_| false), dir.join(".bashrc"));
    }

    #[test]
    fn strips_dup_suffix() {
        assert_eq!(strip_dup_suffix("a (2).txt"), "a.txt");
        assert_eq!(strip_dup_suffix("a (12)"), "a");
        assert_eq!(strip_dup_suffix("a (x).txt"), "a (x).txt");
        assert_eq!(strip_dup_suffix("a ().txt"), "a ().txt");
        assert_eq!(strip_dup_suffix("plain.txt"), "plain.txt");
    }

    #[test]
    fn sanitizes() {
        assert_eq!(sanitize_filename("a<b>:c?.txt"), "a_b__c_.txt");
        assert_eq!(sanitize_filename("  ..  "), "download");
        assert_eq!(sanitize_filename("report."), "report");
        assert_eq!(sanitize_filename("dir/evil\\x"), "dir_evil_x");
    }

    #[test]
    fn normalizes_separators() {
        assert_eq!(
            normalize_dir(Path::new("C:/Users/x/dl")),
            PathBuf::from("C:\\Users\\x\\dl")
        );
    }
}
