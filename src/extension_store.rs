// SPDX-License-Identifier: GPL-3.0-or-later
//! Extensions from the Chrome Web Store. The store's button only works in Chrome, so Ferrix takes
//! the click (ui/content.js), downloads the package from Google's update address as other browsers
//! do, unpacks it into the profile and loads that folder like any unpacked extension.
//!
//! A package (CRX3) is a signed header and a ZIP file. The header must be for the extension asked
//! for: an extension's id is the hash of its public key. The signature itself is not checked:
//! shortcut: trusts HTTPS to Google's address, check it if packages ever come from elsewhere.

use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const MAX_PACKAGE: usize = 200 << 20;
const MAX_UNPACKED: u64 = 1 << 30;

/// The extension id in a store address or a bare id: 32 letters a-p.
pub fn id_from(text: &str) -> Option<String> {
    let is_id = |s: &str| s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b));
    let text = text.trim();
    if is_id(text) {
        return Some(text.to_string());
    }
    let u = url::Url::parse(text).ok()?;
    let detail = match (u.scheme(), u.host_str()?) {
        ("https", "chromewebstore.google.com") => u.path().starts_with("/detail/"),
        ("https", "chrome.google.com") => u.path().starts_with("/webstore/detail/"),
        _ => false,
    };
    let id = u.path_segments()?.find(|s| is_id(s)).map(str::to_string);
    id.filter(|_| detail)
}

/// Folder of the profile that holds the unpacked extensions from the store.
pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join("extensions")
}

/// Download extension `id` and unpack it into the profile; returns its folder.
pub fn fetch(data_dir: &Path, id: &str, engine_version: &str) -> Result<PathBuf, String> {
    // (Not "159.0.1.2 beta".)
    let engine_version = engine_version.split(' ').next().unwrap_or_default();
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&acceptformat=crx3\
         &prodversion={engine_version}&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    let package = crate::net::get_up_to(&url, "Ferrix", 20_000, MAX_PACKAGE)
        .map_err(|e| format!("the download failed ({e})"))?;
    unpack(&package, id, &root(data_dir))
}

fn unpack(package: &[u8], id: &str, root: &Path) -> Result<PathBuf, String> {
    let bad = |_| "the package is damaged".to_string();
    let (key, zip) = open_crx(package, id).ok_or("the store sent something else")?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|_| bad(()))?;
    let mut manifest: Value = {
        let f = zip.by_name("manifest.json").map_err(|_| bad(()))?;
        let text = std::io::read_to_string(f).map_err(|_| bad(()))?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| bad(()))?
    };
    if manifest.get("theme").is_some() {
        return Err("Ferrix can't use Chrome themes".into());
    }
    let version = manifest["version"].as_str().unwrap_or_default();
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(bad(()));
    }
    // A folder per version: the engine may still be running the old one.
    let dir = root.join(id).join(version);
    let _ = std::fs::remove_dir_all(&dir);
    let write = || -> std::io::Result<()> {
        let mut left = MAX_UNPACKED;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            // (`enclosed_name`: never outside the folder.) The store's own signatures stay out:
            // the engine refuses unpacked extensions with files named "_...".
            let Some(name) = f.enclosed_name().filter(|n| !n.starts_with("_metadata")) else {
                continue;
            };
            let to = dir.join(name);
            if f.is_dir() {
                std::fs::create_dir_all(&to)?;
                continue;
            }
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut out = std::fs::File::create(&to)?;
            left -= std::io::copy(&mut std::io::Read::take(&mut f, left), &mut out)?;
            if left == 0 {
                return Err(std::io::Error::other("too large"));
            }
        }
        // The key keeps the extension's id the same as in the store.
        manifest["key"] = key.clone().into();
        std::fs::write(dir.join("manifest.json"), manifest.to_string())
    };
    let mut write = write;
    write().map_err(|e| {
        let _ = std::fs::remove_dir_all(&dir);
        format!("unpacking failed ({e})")
    })?;
    Ok(dir)
}

/// The public key (base64) and the ZIP part of a CRX3 package for extension `id`.
fn open_crx<'a>(d: &'a [u8], id: &str) -> Option<(String, &'a [u8])> {
    let word = |at: usize| Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?));
    if d.get(..4)? != b"Cr24" || word(4)? != 3 {
        return None;
    }
    let (header, zip) = d.get(12..)?.split_at_checked(word(8)? as usize)?;
    // CrxFileHeader: fields 2 (RSA) and 3 (ECDSA) are proofs { 1: public key, 2: signature }.
    let key = fields(header)
        .into_iter()
        .filter(|(n, _)| matches!(n, 2 | 3))
        .filter_map(|(_, proof)| fields(proof).into_iter().find(|(n, _)| *n == 1))
        .map(|(_, key)| key)
        .find(|key| id_of(key) == id)?;
    Some((base64::engine::general_purpose::STANDARD.encode(key), zip))
}

fn id_of(key: &[u8]) -> String {
    Sha256::digest(key)[..16]
        .iter()
        .flat_map(|b| [b >> 4, b & 15])
        .map(|n| char::from(b'a' + n))
        .collect()
}

/// The length-delimited fields of a protocol buffer message: (field number, bytes). Stops at
/// anything else (this header has only such fields).
fn fields(mut d: &[u8]) -> Vec<(u64, &[u8])> {
    fn varint(d: &mut &[u8]) -> Option<u64> {
        let mut v = 0;
        for shift in (0..64).step_by(7) {
            let (b, rest) = d.split_first()?;
            *d = rest;
            v |= u64::from(b & 127) << shift;
            if b & 128 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = Vec::new();
    while let Some(tag) = varint(&mut d).filter(|t| t & 7 == 2) {
        let Some((field, rest)) = varint(&mut d)
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| d.split_at_checked(n))
        else {
            break;
        };
        out.push((tag >> 3, field));
        d = rest;
    }
    out
}

/// What to ask before adding the unpacked extension in `dir`: its name, and what it may do in
/// plain words.
pub fn describe(dir: &Path) -> Option<(String, Vec<String>)> {
    let m: Value =
        serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).ok()?).ok()?;
    Some((name(dir, &m), asks(&m)))
}

/// The extension's name; "__MSG_key__" stands for a text in its default language.
fn name(dir: &Path, m: &Value) -> String {
    let name = m["name"].as_str().unwrap_or_default();
    let translated = || {
        let key = name.strip_prefix("__MSG_")?.strip_suffix("__")?;
        let file = dir
            .join("_locales")
            .join(m["default_locale"].as_str()?)
            .join("messages.json");
        let text: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        let entry = text
            .as_object()?
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))?;
        Some(entry.1["message"].as_str()?.to_string())
    };
    translated().unwrap_or_else(|| name.to_string())
}

/// An extension's toolbar button.
pub struct Button {
    pub name: String,
    /// `data:` address of its icon.
    pub icon: Option<String>,
    /// The page of its pop-up.
    pub popup: Option<String>,
}

pub fn button(dir: &Path) -> Option<Button> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let m: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let action = ["action", "browser_action", "page_action"]
        .iter()
        .find_map(|k| m.get(k))
        .unwrap_or(&Value::Null);
    // One picture, or by size: the smallest that is sharp at 200%, else the largest.
    let pick = |v: &Value| -> Option<String> {
        if let Some(s) = v.as_str() {
            return Some(s.to_string());
        }
        let mut sizes: Vec<(u32, &str)> = v
            .as_object()?
            .iter()
            .filter_map(|(k, p)| Some((k.parse().ok()?, p.as_str()?)))
            .collect();
        sizes.sort_unstable();
        let best = sizes.iter().find(|(n, _)| *n >= 32).or(sizes.last())?;
        Some(best.1.to_string())
    };
    let icon = pick(&m["icons"])
        .or_else(|| pick(&action["default_icon"]))
        .and_then(|p| {
            let p = Path::new(p.trim_start_matches('/')).to_path_buf();
            let inside = p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
            let kind = match p.extension()?.to_str()? {
                "svg" => "svg+xml",
                "jpg" => "jpeg",
                k => k,
            };
            let bytes = std::fs::read(dir.join(&p)).ok().filter(|_| inside)?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            Some(format!("data:image/{kind};base64,{data}"))
        });
    let popup = action["default_popup"].as_str().filter(|p| !p.is_empty());
    Some(Button {
        name: name(dir, &m),
        icon,
        popup: popup.map(str::to_string),
    })
}

fn asks(m: &Value) -> Vec<String> {
    let list = |v: &Value| -> Vec<String> {
        let texts = v.as_array().into_iter().flatten().filter_map(Value::as_str);
        texts.map(str::to_string).collect()
    };
    let permissions = list(&m["permissions"]);
    let scripts = m["content_scripts"].as_array().into_iter().flatten();
    // Version 2 manifests list sites among the permissions.
    let mut sites: Vec<String> = permissions
        .iter()
        .filter(|p| p.contains("://") || *p == "<all_urls>")
        .cloned()
        .chain(list(&m["host_permissions"]))
        .chain(scripts.flat_map(|s| list(&s["matches"])))
        .collect();
    let all = |s: &String| {
        s == "<all_urls>" || s.split_once("://").is_some_and(|(_, r)| r.starts_with("*/"))
    };
    let mut out = Vec::new();
    if sites.iter().any(all) {
        out.push("Read and change everything on every website you visit".to_string());
    } else if !sites.is_empty() {
        for s in &mut sites {
            let host = s.split_once("://").map_or(s.as_str(), |(_, r)| r);
            *s = host.split('/').next().unwrap_or(host).replace("*.", "");
        }
        sites.sort();
        sites.dedup();
        let more = sites.len().saturating_sub(5);
        sites.truncate(5);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        out.push(format!("Read and change everything on {}{more}", sites.join(", ")));
    }
    for (permission, text) in [
        ("history", "Read and change your browsing history"),
        ("tabs", "See the addresses and titles of your tabs"),
        ("webNavigation", "See the addresses and titles of your tabs"),
        ("cookies", "Read and change cookies (these keep you signed in)"),
        ("bookmarks", "Read and change bookmarks"),
        ("downloads", "Manage your downloads"),
        ("clipboardRead", "Read what you copy"),
        ("privacy", "Change privacy settings"),
        ("proxy", "Send your traffic through other servers"),
        ("debugger", "Control and watch pages with developer tools"),
        ("nativeMessaging", "Work with other programs on this PC"),
        ("management", "Manage your other extensions"),
        ("geolocation", "Know where you are"),
        ("webRequest", "Watch the requests pages make"),
    ] {
        let text = text.to_string();
        if permissions.iter().any(|p| p == permission) && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// Delete the store's copy an extension was loaded from (`folder`); any other folder is the
/// user's own and stays. `keep`: the version to leave (after an update).
pub fn clean(data_dir: &Path, id: &str, keep: Option<&Path>) {
    if id_from(id).as_deref() != Some(id) {
        return;
    }
    let dir = root(data_dir).join(id);
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if Some(e.path().as_path()) != keep {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    // Only when it is empty now.
    let _ = std::fs::remove_dir(&dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;
    use std::io::Write;

    #[test]
    fn ids_only_from_the_store() {
        let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        for t in [
            id.to_string(),
            format!("https://chromewebstore.google.com/detail/dark-reader/{id}?hl=nl"),
            format!("https://chromewebstore.google.com/detail/{id}"),
            format!("https://chrome.google.com/webstore/detail/dark-reader/{id}"),
        ] {
            assert_eq!(id_from(&t).as_deref(), Some(id), "{t}");
        }
        for t in [
            format!("https://chromewebstore.google.com.evil.test/detail/x/{id}"),
            format!("http://chromewebstore.google.com/detail/x/{id}"),
            format!("https://evil.test/?u=https://chromewebstore.google.com/detail/x/{id}"),
            format!("https://chromewebstore.google.com/reviews/{id}"),
            r"C:\ext\folder".to_string(),
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz".to_string(),
        ] {
            assert_eq!(id_from(&t), None, "{t}");
        }
    }

    fn package(key: &[u8], files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        let zip = z.finish().unwrap().into_inner();
        let len = |n: usize| u8::try_from(n).unwrap();
        let proof = [&[0x0a, len(key.len())], key, &[0x12, 1, 0]].concat();
        let header = [&[0x12, len(proof.len())], proof.as_slice()].concat();
        let n = u32::try_from(header.len()).unwrap().to_le_bytes();
        [b"Cr24", &3u32.to_le_bytes(), &n, header.as_slice(), &zip].concat()
    }

    #[test]
    fn unpacks_only_the_right_package_and_inside_its_folder() {
        let tmp = TempDir::new("crx");
        let root = root(&tmp.0);
        let id = id_of(b"a key");
        let files = [
            ("manifest.json", r#"{"manifest_version":3,"name":"__MSG_N__","version":"1.2","default_locale":"en",
                "host_permissions":["*://*/*"],"permissions":["storage","tabs","webNavigation"]}"#),
            ("_locales/en/messages.json", r#"{"n":{"message":"Nice name"}}"#),
            ("js/a.js", "1"),
            ("_metadata/verified_contents.json", "{}"),
            ("../../../out.txt", "escaped"),
        ];
        let p = package(b"a key", &files);
        assert!(unpack(&p, &id_of(b"another"), &root).is_err(), "someone else's package");
        assert!(unpack(b"<html>", &id, &root).is_err());
        let dir = unpack(&p, &id, &root).unwrap();
        assert_eq!(dir, root.join(&id).join("1.2"));
        assert!(dir.join("js/a.js").exists() && !dir.join("_metadata").exists());
        assert!(!tmp.0.join("out.txt").exists() && !root.join("out.txt").exists());
        let m: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(m["key"], base64::engine::general_purpose::STANDARD.encode(b"a key"));
        let (name, asks) = describe(&dir).unwrap();
        assert_eq!(name, "Nice name");
        assert_eq!(asks.len(), 2, "every site, and tabs once: {asks:?}");
        clean(&tmp.0, &id, Some(&dir));
        assert!(dir.exists());
        clean(&tmp.0, "..", None);
        clean(&tmp.0, &id, None);
        assert!(!root.join(&id).exists() && root.exists());
        let theme = package(b"k", &[("manifest.json", r#"{"version":"1","theme":{}}"#)]);
        assert!(unpack(&theme, &id_of(b"k"), &root).unwrap_err().contains("themes"));
    }

    #[test]
    fn toolbar_button() {
        let tmp = TempDir::new("extbtn");
        std::fs::create_dir_all(tmp.0.join("i")).unwrap();
        std::fs::write(tmp.0.join("i/b.png"), "png").unwrap();
        let write = |t: &str| std::fs::write(tmp.0.join("manifest.json"), t).unwrap();
        write(r#"{"name":"A","icons":{"16":"i/a.png","48":"/i/b.png","128":"i/c.png"},"action":{"default_popup":"p.html"}}"#);
        let b = button(&tmp.0).unwrap();
        assert_eq!((b.name.as_str(), b.popup.as_deref()), ("A", Some("p.html")));
        assert_eq!(b.icon.unwrap(), "data:image/png;base64,cG5n");
        write(r#"{"name":"A","icons":{"48":"../secret.png"}}"#);
        let b = button(&tmp.0).unwrap();
        assert!(b.icon.is_none() && b.popup.is_none());
    }

    #[test]
    fn says_which_sites() {
        let m = serde_json::json!({"content_scripts": [{"matches": ["https://*.a.test/*", "*://b.test/x"]}],
            "host_permissions": ["https://a.test/*"]});
        assert_eq!(asks(&m), ["Read and change everything on a.test, b.test"]);
        assert!(asks(&serde_json::json!({"permissions": ["storage"]})).is_empty());
    }
}
