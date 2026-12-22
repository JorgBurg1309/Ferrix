// SPDX-License-Identifier: GPL-3.0-or-later
//! Updating Ferrix from Settings > About. Only when the user asks: Ferrix never looks for updates
//! by itself. The newest release on GitHub names the installer; it is downloaded, compared with
//! the release's checksum file and started, and it starts the new Ferrix when it is done.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const LATEST: &str = "https://api.github.com/repos/JorgBurg1309/Ferrix/releases/latest";
/// Where the files of a release must be: nothing else is downloaded or started.
const FILES: &str = "https://github.com/JorgBurg1309/Ferrix/releases/download/";
const AGENT: &str = "Ferrix";
const MAX_INSTALLER: usize = 300 << 20;

/// A release newer than this Ferrix.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: String,
    file: String,
    url: String,
    sums: String,
}

/// The newest release if it is newer than this one, else `None`.
pub fn check() -> Result<Option<Update>, String> {
    let body = crate::net::get(LATEST, AGENT, 10_000)?;
    let release = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    read(&release, env!("CARGO_PKG_VERSION"))
}

fn read(release: &Value, own: &str) -> Result<Option<Update>, String> {
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let (new, now) = (number(version), number(own));
    if new.is_none() || new <= now {
        return if new.is_some() { Ok(None) } else { Err("no release found".into()) };
    }
    let file = format!("Ferrix-Setup-{version}.exe");
    let url = |name: &str| {
        release["assets"]
            .as_array()?
            .iter()
            .find(|a| a["name"] == name)?["browser_download_url"]
            .as_str()
            .filter(|u| u.starts_with(FILES))
            .map(str::to_string)
    };
    match (url(&file), url("SHA256SUMS.txt")) {
        (Some(u), Some(sums)) => Ok(Some(Update {
            version: version.to_string(),
            file,
            url: u,
            sums,
        })),
        // A release for Android only, say.
        _ => Ok(None),
    }
}

/// "1.2.3" as numbers; `None` for anything else.
fn number(v: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = v.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// Whether this copy was put here by the installer (which can then replace it).
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|p| p.with_file_name("unins000.exe").exists())
}

/// Download the update's installer into the profile and check it; returns its path.
pub fn download(update: &Update, data_dir: &Path) -> Result<PathBuf, String> {
    let sums = crate::net::get(&update.sums, AGENT, 10_000)?;
    let want = sum_of(&String::from_utf8_lossy(&sums), &update.file)
        .ok_or("the release has no checksum for the installer")?;
    let body = crate::net::get_up_to(&update.url, AGENT, 30_000, MAX_INSTALLER)?;
    if hex(&Sha256::digest(&body)) != want {
        return Err("the download is damaged".into());
    }
    let dir = data_dir.join("update");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join(&update.file);
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&path, body))
        .map_err(|e| e.to_string())?;
    Ok(path)
}

/// The checksum of `file` in a `sha256sum` listing.
fn sum_of(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (sum, name) = l.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == file && sum.len() == 64)
            .then(|| sum.to_lowercase())
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Start the installer: only its progress window shows, and it opens Ferrix again (`/RELAUNCH`,
/// see installer/ferrix.iss). It installs where and for whom Ferrix was installed before.
pub fn start(installer: &Path) -> std::io::Result<()> {
    std::process::Command::new(installer)
        .args(["/SILENT", "/NORESTART", "/RELAUNCH=1"])
        .spawn()
        .map(|_| ())
}

/// Remove the installer of an update that is done.
pub fn clean(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(data_dir.join("update"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, base: &str) -> Value {
        let asset = |n: &str| serde_json::json!({"name": n, "browser_download_url": format!("{base}{tag}/{n}")});
        serde_json::json!({"tag_name": tag, "assets": [asset("Ferrix-0.9.0.apk"),
            asset(&format!("Ferrix-Setup-{}.exe", &tag[1..])), asset("SHA256SUMS.txt")]})
    }

    #[test]
    fn only_newer_releases_from_our_page() {
        let v = |tag, own| read(&release(tag, FILES), own).unwrap().map(|u| u.version);
        assert_eq!(v("v0.9.10", "0.9.9").as_deref(), Some("0.9.10"));
        assert_eq!(v("v1.0.0", "0.9.9").as_deref(), Some("1.0.0"));
        assert_eq!(v("v0.9.1", "0.9.1"), None);
        assert_eq!(v("v0.9.0", "0.9.1"), None);
        assert_eq!(read(&release("v9.0.0", "https://evil.test/"), "0.9.1").unwrap(), None);
        assert!(read(&serde_json::json!({"message": "rate limit"}), "0.9.1").is_err());
        let mut android = release("v0.9.2", FILES);
        android["assets"].as_array_mut().unwrap().remove(1);
        assert_eq!(read(&android, "0.9.1").unwrap(), None);
    }

    /// Against the real newest release: `cargo test real_release -- --ignored`.
    #[test]
    #[ignore = "downloads 34 MB"]
    fn real_release_downloads_and_checks_out() {
        let body = crate::net::get(LATEST, AGENT, 10_000).unwrap();
        let mut update = read(&serde_json::from_slice(&body).unwrap(), "0.0.1").unwrap().unwrap();
        let tmp = crate::storage::test_util::TempDir::new("update");
        let path = download(&update, &tmp.0).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"MZ"));
        // The checksum of one file never passes for another.
        update.url = update.url.replace(&update.file, "SHA256SUMS.txt");
        assert!(download(&update, &tmp.0).unwrap_err().contains("damaged"));
        clean(&tmp.0);
        assert!(!path.exists());
    }

    #[test]
    fn finds_the_checksum() {
        let a = "A".repeat(64);
        let sums = format!("{}  Ferrix-0.9.0.apk\n{a} *Ferrix-Setup-0.9.2.exe\r\n", "b".repeat(64));
        assert_eq!(sum_of(&sums, "Ferrix-Setup-0.9.2.exe").unwrap(), "a".repeat(64));
        assert!(sum_of(&sums, "Ferrix-Setup-0.9.3.exe").is_none());
        assert_eq!(hex(&Sha256::digest(b"abc"))[..8], *"ba7816bf");
    }
}
