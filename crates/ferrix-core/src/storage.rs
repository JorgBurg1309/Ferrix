// SPDX-License-Identifier: GPL-3.0-or-later
//! Tiny JSON-file persistence layer. A `Storage` is either backed by a
//! directory or memory-only (private windows): memory-only storage never
//! touches the disk.

use serde::{Serialize, de::DeserializeOwned};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

/// Files are written by one background thread, in order, so the UI never waits for the disk.
enum Job {
    Write { path: PathBuf, bytes: Vec<u8> },
    Append { path: PathBuf, bytes: Vec<u8> },
    Flush(Sender<()>),
}

static WRITER: Mutex<Option<Sender<Job>>> = Mutex::new(None);

fn writer() -> Option<Sender<Job>> {
    let mut w = WRITER.lock().ok()?;
    if w.is_none() {
        let (tx, rx) = channel::<Job>();
        let spawned = std::thread::Builder::new()
            .name("ferrix-storage".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        Job::Write { path, bytes } => {
                            if let Err(e) = write_atomic(&path, &bytes) {
                                eprintln!("[storage] could not save {}: {e}", path.display());
                            }
                        }
                        Job::Append { path, bytes } => {
                            if let Err(e) = append(&path, &bytes) {
                                eprintln!("[storage] could not save {}: {e}", path.display());
                            }
                        }
                        Job::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        if spawned.is_ok() {
            *w = Some(tx);
        }
    }
    w.clone()
}

/// Write a file atomically: a temp file next to it, then rename over it.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn append(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(bytes)
}

/// Wait (up to 5 s) until every save asked for so far is on disk. Call before exiting.
pub fn flush_writes() {
    let tx = WRITER.lock().ok().and_then(|w| w.clone());
    if let Some(tx) = tx {
        let (done, wait) = channel();
        if tx.send(Job::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
        }
    }
}

#[derive(Debug, Clone)]
pub struct Storage {
    dir: Option<PathBuf>,
}

impl Storage {
    /// Disk-backed storage rooted at `dir` (created lazily on first save).
    pub fn on_disk(dir: impl Into<PathBuf>) -> Self {
        Storage {
            dir: Some(dir.into()),
        }
    }

    /// Storage that never reads or writes files.
    pub fn memory() -> Self {
        Storage { dir: None }
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn is_memory(&self) -> bool {
        self.dir.is_none()
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn dir(&self) -> Option<&std::path::Path> {
        self.dir.as_deref()
    }

    /// Load `name` or return `T::default()` if missing/corrupt/memory-only.
    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let Some(dir) = &self.dir else {
            return T::default();
        };
        // Read what was saved last, not an older file.
        flush_writes();
        let path = dir.join(name);
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!(
                    "[storage] {} is corrupt ({e}); using defaults",
                    path.display()
                );
                // Keep a copy of the corrupt file for inspection.
                let _ = fs::copy(&path, path.with_extension("json.corrupt"));
                T::default()
            }),
            Err(_) => T::default(),
        }
    }

    /// Save `value` as `name`: serialized now, written atomically (temp file, then rename) by
    /// the background writer. A no-op for memory-only storage.
    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        let path = dir.join(name);
        let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
        match writer() {
            Some(w) => w
                .send(Job::Write { path, bytes })
                .map_err(|_| io::Error::other("storage writer stopped")),
            None => write_atomic(&path, &bytes),
        }
    }

    /// Whether `name` exists on disk (false for memory-only storage).
    pub fn exists(&self, name: &str) -> bool {
        self.dir.as_ref().is_some_and(|d| d.join(name).is_file())
    }

    /// The bytes of `name`, or None if missing or memory-only.
    pub fn load_bytes(&self, name: &str) -> Option<Vec<u8>> {
        let dir = self.dir.as_ref()?;
        flush_writes();
        fs::read(dir.join(name)).ok()
    }

    fn send(&self, name: &str, job: impl FnOnce(PathBuf) -> Job) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        let job = job(dir.join(name));
        match writer() {
            Some(w) => w.send(job).map_err(|_| io::Error::other("storage writer stopped")),
            None => match job {
                Job::Write { path, bytes } => write_atomic(&path, &bytes),
                Job::Append { path, bytes } => append(&path, &bytes),
                Job::Flush(_) => Ok(()),
            },
        }
    }

    /// Replace `name` with `bytes` (atomically, by the background writer).
    pub fn save_bytes(&self, name: &str, bytes: Vec<u8>) -> io::Result<()> {
        self.send(name, |path| Job::Write { path, bytes })
    }

    /// Add `bytes` to the end of `name` (by the background writer, after earlier saves).
    pub fn append_bytes(&self, name: &str, bytes: Vec<u8>) -> io::Result<()> {
        self.send(name, |path| Job::Append { path, bytes })
    }

    /// Write `bytes` to `name` now, on this thread; for migrations that must be on disk
    /// before the old file is moved away.
    pub fn write_now(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        match &self.dir {
            Some(dir) => {
                flush_writes();
                write_atomic(&dir.join(name), bytes)
            }
            None => Ok(()),
        }
    }

    /// Rename `from` to `to` (a backup); no-op for memory-only storage or a missing file.
    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        flush_writes();
        match fs::rename(dir.join(from), dir.join(to)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Remove a stored file (no-op if missing or memory-only).
    pub fn remove(&self, name: &str) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        flush_writes();
        match fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Default application data directory: `%LOCALAPPDATA%\Ferrix`,
/// overridable with the `RB_DATA_DIR` environment variable (used for testing).
pub fn default_data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("RB_DATA_DIR") {
        return PathBuf::from(d);
    }
    let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Ferrix");
    // Profiles created under earlier names; move the first one found over once.
    for old_name in ["RustSurf", "RustBrowser"] {
        let old = base.join(old_name);
        if !dir.exists() && old.is_dir() {
            let _ = std::fs::rename(&old, &dir);
        }
    }
    dir
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// A record deleted at `at` (ms), kept so a later sync can delete it on other devices too.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct Tombstone {
    pub id: String,
    pub at: i64,
}

/// Tombstones kept per store, newest last.
// shortcut: oldest tombstones are dropped past this; when sync lands, drop only those all devices have seen.
pub const MAX_TOMBSTONES: usize = 1000;

pub fn bury(tombstones: &mut Vec<Tombstone>, id: String, at: i64) {
    tombstones.retain(|t| t.id != id);
    tombstones.push(Tombstone { id, at });
    let extra = tombstones.len().saturating_sub(MAX_TOMBSTONES);
    tombstones.drain(..extra);
}

/// A random 128-bit id in hex, unique across devices: the sync identity of a record.
pub fn new_guid() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let half = || {
        // RandomState is seeded from the OS once per process, then varies per instance.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_i64(now_ms());
        h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
        h.finish()
    };
    format!("{:016x}{:016x}", half(), half())
}

#[cfg(any(test, feature = "test-util"))]
pub mod test_util {
    use std::path::PathBuf;

    /// A unique temporary directory removed on drop.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "rb-test-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&p);
            TempDir(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::TempDir;
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, Default, PartialEq, Debug)]
    struct Thing {
        a: u32,
        b: String,
    }

    #[test]
    fn round_trip_on_disk() {
        let t = TempDir::new("storage");
        let s = Storage::on_disk(&t.0);
        assert_eq!(s.load::<Thing>("x.json"), Thing::default());
        let v = Thing {
            a: 7,
            b: "hi".into(),
        };
        s.save("x.json", &v).unwrap();
        assert_eq!(s.load::<Thing>("x.json"), v);
        assert!(!t.0.join("x.json.tmp").exists());
        s.remove("x.json").unwrap();
        s.remove("x.json").unwrap();
        assert_eq!(s.load::<Thing>("x.json"), Thing::default());
    }

    #[test]
    fn corrupt_file_gives_default() {
        let t = TempDir::new("corrupt");
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::write(t.0.join("x.json"), b"{not json").unwrap();
        let s = Storage::on_disk(&t.0);
        assert_eq!(s.load::<Thing>("x.json"), Thing::default());
        assert!(t.0.join("x.json.corrupt").exists());
    }

    #[test]
    fn memory_storage_never_writes() {
        let s = Storage::memory();
        assert!(s.is_memory());
        s.save(
            "x.json",
            &Thing {
                a: 1,
                b: "x".into(),
            },
        )
        .unwrap();
        assert_eq!(s.load::<Thing>("x.json"), Thing::default());
        assert!(s.dir().is_none());
    }
}
