//! Tiny JSON-file persistence layer. A `Storage` is either backed by a
//! directory or memory-only (private windows): memory-only storage never
//! touches the disk.

use serde::{Serialize, de::DeserializeOwned};
use std::fs;
use std::io;
use std::path::PathBuf;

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

    #[cfg(test)]
    pub fn is_memory(&self) -> bool {
        self.dir.is_none()
    }

    #[cfg(test)]
    pub fn dir(&self) -> Option<&std::path::Path> {
        self.dir.as_deref()
    }

    /// Load `name` or return `T::default()` if missing/corrupt/memory-only.
    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let Some(dir) = &self.dir else {
            return T::default();
        };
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

    /// Atomically save `value` as `name` (write temp file, then rename).
    /// A no-op for memory-only storage.
    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        fs::create_dir_all(dir)?;
        let path = dir.join(name);
        let tmp = dir.join(format!("{name}.tmp"));
        let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)
    }

    #[cfg(test)]
    /// Remove a stored file (no-op if missing or memory-only).
    pub fn remove(&self, name: &str) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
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
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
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
