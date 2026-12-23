// SPDX-License-Identifier: GPL-3.0-or-later
//! Importing passwords from the CSV file other browsers export (Chrome, Edge, Firefox), and
//! exporting the saved ones as such a file.
//!
//! WebView2 keeps the saved passwords and has no call to add any, so they are written into its
//! store (Chromium's `Login Data` database) directly. That works only while the engine is not
//! running: `stage` keeps the logins from the file, encrypted for this Windows user, and the next
//! start puts them in (`apply`) before the first webview exists. The store's format is Chromium's
//! own, not a documented one: `apply` works in one transaction, on a store it backed up first,
//! and leaves everything as it was when anything is not as expected.

use crate::sync_service::dpapi;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use serde::{Deserialize, Serialize};
use std::path::Path;

const STAGED: &str = "passwords-import.bin";
/// The store as it was before the last import (its passwords are encrypted, as in the store).
const BACKUP: &str = "passwords-before-import.db";
/// Chromium's password store, in the engine's folder.
const STORE: &str = "Default/Login Data";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Login {
    pub url: String,
    pub username: String,
    pub password: String,
}

/// The logins in an exported file, and how many rows were left out (no web address, as for
/// Android apps, or no password). `None`: not a password export.
pub fn parse(csv: &str) -> Option<(Vec<Login>, usize)> {
    let mut rows = rows(csv.trim_start_matches('\u{feff}')).into_iter();
    let head = rows.next()?;
    let col = |name: &str| head.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let (url, user, pass) = (col("url")?, col("username")?, col("password")?);
    let (mut logins, mut skipped) = (Vec::new(), 0);
    for r in rows {
        let get = |i: usize| r.get(i).cloned().unwrap_or_default();
        let login = Login {
            url: get(url),
            username: get(user),
            password: get(pass),
        };
        if login.password.is_empty() || origin(&login.url).is_none() {
            skipped += 1;
        } else {
            logins.push(login);
        }
    }
    Some((logins, skipped))
}

/// `https://site.example/` for a web address: how the store names a site.
fn origin(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    (matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        .then(|| format!("{}/", u.origin().ascii_serialization()))
}

/// CSV rows (RFC 4180: quoted fields may hold commas, line breaks and doubled quotes).
fn rows(s: &str) -> Vec<Vec<String>> {
    let (mut out, mut row, mut field, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted && it.peek() == Some(&'\n') => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        out.push(row);
    }
    out.retain(|r| r.iter().any(|f| !f.is_empty()));
    out
}

/// Keep `logins` for the next start, with any still waiting there. False when that failed.
pub fn stage(data_dir: &Path, logins: Vec<Login>) -> bool {
    let mut all = staged(data_dir).unwrap_or_default();
    all.extend(logins);
    serde_json::to_vec(&all)
        .ok()
        .and_then(|plain| dpapi(&plain, true))
        .is_some_and(|sealed| {
            ferrix_core::storage::write_atomic(&data_dir.join(STAGED), &sealed).is_ok()
        })
}

fn staged(data_dir: &Path) -> Option<Vec<Login>> {
    let sealed = std::fs::read(data_dir.join(STAGED)).ok()?;
    serde_json::from_slice(&dpapi(&sealed, false)?).ok()
}

/// Forget logins that wait for the next start, and the copy of the store (saved passwords are
/// being deleted).
pub fn forget(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(STAGED));
    let _ = std::fs::remove_file(data_dir.join(BACKUP));
}

/// Put the waiting logins into the store; call before the first webview exists. Returns what to
/// tell the user, `None` when nothing was waiting or it has to wait for another start (the
/// engine still holds the store, or has not made it yet).
pub fn apply(data_dir: &Path) -> Option<String> {
    let path = data_dir.join(STAGED);
    if !path.exists() {
        return None;
    }
    let engine = data_dir.join("webview2").join("EBWebView");
    let result = match staged(data_dir) {
        None => Err("the waiting passwords can't be read".to_string()),
        Some(_) if !engine.join(STORE).exists() => return None,
        Some(logins) => match write(&engine, &data_dir.join(BACKUP), &logins) {
            Err(Fail::Busy) => return None,
            Err(Fail::Other(why)) => Err(why),
            Ok(n) => Ok((n, logins.len() - n)),
        },
    };
    let _ = std::fs::remove_file(&path);
    Some(match result {
        Ok((n, 0)) => format!("Passwords imported: {n}."),
        Ok((n, had)) => format!("Passwords imported: {n}. Already saved here: {had}."),
        Err(why) => format!("The passwords could not be imported ({why}). Nothing was changed."),
    })
}

enum Fail {
    /// The engine is using the store.
    Busy,
    Other(String),
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Fail {
        use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
        match e.sqlite_error_code() {
            Some(DatabaseBusy | DatabaseLocked) => Fail::Busy,
            _ => Fail::Other(e.to_string()),
        }
    }
}

/// Add the logins the store does not have yet; returns how many. All of them or none.
fn write(engine: &Path, backup: &Path, logins: &[Login]) -> Result<usize, Fail> {
    let other = |s: &str| Fail::Other(s.to_string());
    let cipher = store_key(engine).ok_or_else(|| other("no key for the password store"))?;
    let store = engine.join(STORE);
    let mut db = rusqlite::Connection::open_with_flags(
        &store,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
    // A password saved earlier must open with this key: else the engine now encrypts another way.
    let old: Option<Vec<u8>> = tx
        .query_row(
            "SELECT password_value FROM logins WHERE length(password_value) > 0 LIMIT 1",
            [],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e),
        })?;
    if old.is_some_and(|b| open(&cipher, &b).is_none()) {
        return Err(other("the password store has a new format"));
    }
    std::fs::copy(&store, backup).map_err(|e| Fail::Other(e.to_string()))?;
    // Microseconds since 1601, as Chromium counts.
    let now = (crate::storage::now_ms() + 11_644_473_600_000) * 1000;
    let mut added = 0;
    for l in logins {
        let Some(site) = origin(&l.url) else { continue };
        let secret = seal(&cipher, l.password.as_bytes())
            .ok_or_else(|| other("a password could not be encrypted"))?;
        added += tx.execute(
            "INSERT INTO logins (origin_url, action_url, username_element, username_value,
                password_element, password_value, submit_element, signon_realm, date_created,
                blacklisted_by_user, scheme, password_type, times_used, form_data, display_name,
                icon_url, federation_url, skip_zero_click, generation_upload_status,
                possible_username_pairs, moving_blocked_for, date_password_modified)
             SELECT ?1, '', '', ?2, '', ?3, '', ?1, ?4, 0, 0, 0, 0, x'', '', '', '', 0, 0, x'', x'', ?4
             WHERE NOT EXISTS (SELECT 1 FROM logins
                WHERE signon_realm = ?1 AND username_value = ?2 AND blacklisted_by_user = 0)",
            rusqlite::params![site, l.username, secret, now],
        )?;
    }
    tx.commit()?;
    Ok(added)
}

/// The saved logins, and how many could not be decrypted. Works while the engine runs.
pub fn saved(data_dir: &Path) -> Result<(Vec<Login>, usize), String> {
    let engine = data_dir.join("webview2").join("EBWebView");
    let store = engine.join(STORE);
    if !store.exists() {
        return Ok((Vec::new(), 0));
    }
    let cipher = store_key(&engine).ok_or("no key for the password store")?;
    // The engine keeps its store locked; `immutable` reads the file without asking for a lock.
    let mut uri = url::Url::from_file_path(&store).map_err(|()| "no path to the password store")?;
    uri.set_query(Some("immutable=1"));
    let read = || -> rusqlite::Result<Vec<(String, String, Vec<u8>)>> {
        use rusqlite::OpenFlags;
        let db = rusqlite::Connection::open_with_flags(
            uri.as_str(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )?;
        db.prepare(
            "SELECT origin_url, username_value, password_value FROM logins
             WHERE blacklisted_by_user = 0 AND length(password_value) > 0 ORDER BY origin_url",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect()
    };
    let (mut logins, mut unreadable) = (Vec::new(), 0);
    for (url, username, secret) in read().map_err(|e| e.to_string())? {
        match open(&cipher, &secret).and_then(|p| String::from_utf8(p).ok()) {
            Some(password) => logins.push(Login {
                url,
                username,
                password,
            }),
            None => unreadable += 1,
        }
    }
    Ok((logins, unreadable))
}

/// `logins` as the CSV file Chrome, Edge, Firefox and `parse` read.
pub fn to_csv(logins: &[Login]) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = "url,username,password\r\n".to_string();
    for l in logins {
        let row = [&l.url, &l.username, &l.password].map(|f| quote(f));
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

/// The key the engine encrypts passwords with, itself encrypted for this Windows user.
fn store_key(engine: &Path) -> Option<Aes256Gcm> {
    use base64::Engine;
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(engine.join("Local State")).ok()?).ok()?;
    let sealed = base64::engine::general_purpose::STANDARD
        .decode(state["os_crypt"]["encrypted_key"].as_str()?)
        .ok()?;
    Aes256Gcm::new_from_slice(&dpapi(sealed.strip_prefix(b"DPAPI")?, false)?).ok()
}

/// Chromium's format: "v10", a 12-byte nonce, then the AES-256-GCM text and tag.
fn seal(cipher: &Aes256Gcm, plain: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).ok()?;
    let mut out = [b"v10".as_slice(), &nonce].concat();
    out.extend(cipher.encrypt(&Nonce::from(nonce), plain).ok()?);
    Some(out)
}

fn open(cipher: &Aes256Gcm, blob: &[u8]) -> Option<Vec<u8>> {
    let (nonce, text) = blob.strip_prefix(b"v10")?.split_at_checked(12)?;
    let nonce: [u8; 12] = nonce.try_into().ok()?;
    cipher.decrypt(&Nonce::from(nonce), text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    fn login(url: &str, username: &str, password: &str) -> Login {
        let [url, username, password] = [url, username, password].map(str::to_string);
        Login { url, username, password }
    }

    #[test]
    fn reads_exports() {
        let chrome = "\u{feff}name,url,username,password,note\r\n\
            a,https://a.test/login?x=1,me@a.test,\"p,\"\"w\"\"\nd\",\r\n\
            app,android://hash@com.app/,me,pw,\r\n\
            none,https://b.test/,me,,\r\n\r\n";
        let (l, skipped) = parse(chrome).unwrap();
        assert_eq!(l, vec![login("https://a.test/login?x=1", "me@a.test", "p,\"w\"\nd")]);
        assert_eq!(skipped, 2);
        let firefox = "\"url\",\"username\",\"password\",\"httpRealm\"\n\"http://c.test:81\",\"\",\" p \",";
        assert_eq!(parse(firefox).unwrap().0, vec![login("http://c.test:81", "", " p ")]);
        assert!(parse("title,address\nx,y\n").is_none() && parse("").is_none());
        assert_eq!(origin("https://A.test/x?y").unwrap(), "https://a.test/");
        assert_eq!(origin("http://c.test:81").unwrap(), "http://c.test:81/");
    }

    #[test]
    fn exported_file_reads_back() {
        let l = vec![login("https://a.test/", "m,e", "p\"w\r\nd "), login("http://b.test/", "", "=x")];
        assert_eq!(parse(&to_csv(&l)).unwrap(), (l, 0));
    }

    /// The columns `write` uses, as WebView2 159 makes them.
    const TABLE: &str = "CREATE TABLE logins (origin_url VARCHAR NOT NULL, action_url VARCHAR,
        username_element VARCHAR, username_value VARCHAR, password_element VARCHAR,
        password_value BLOB, submit_element VARCHAR, signon_realm VARCHAR NOT NULL,
        date_created INTEGER NOT NULL, blacklisted_by_user INTEGER NOT NULL, scheme INTEGER NOT NULL,
        password_type INTEGER, times_used INTEGER, form_data BLOB, display_name VARCHAR,
        icon_url VARCHAR, federation_url VARCHAR, skip_zero_click INTEGER,
        generation_upload_status INTEGER, possible_username_pairs BLOB,
        id INTEGER PRIMARY KEY AUTOINCREMENT, date_last_used INTEGER NOT NULL DEFAULT 0,
        moving_blocked_for BLOB, date_password_modified INTEGER NOT NULL DEFAULT 0,
        UNIQUE (origin_url, username_element, username_value, password_element, signon_realm))";

    #[test]
    fn stages_encrypted_and_applies_once() {
        use base64::Engine;
        let dir = TempDir::new("pwimport");
        let d = dir.0.as_path();
        assert!(apply(d).is_none(), "nothing waiting");
        assert!(stage(d, vec![login("https://a.test/x", "me", "secret-one")]));
        let raw = std::fs::read(d.join(STAGED)).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));
        assert!(apply(d).is_none() && d.join(STAGED).exists(), "no store yet: waits");

        let engine = d.join("webview2/EBWebView");
        std::fs::create_dir_all(engine.join("Default")).unwrap();
        let key = [b"DPAPI".to_vec(), dpapi(&[7; 32], true).unwrap()].concat();
        let key = base64::engine::general_purpose::STANDARD.encode(key);
        let state = serde_json::json!({"os_crypt": {"encrypted_key": key}});
        std::fs::write(engine.join("Local State"), state.to_string()).unwrap();
        let db = rusqlite::Connection::open(engine.join(STORE)).unwrap();
        db.execute(TABLE, []).unwrap();
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(apply(d).is_none() && d.join(STAGED).exists(), "in use: waits");
        db.execute_batch("COMMIT").unwrap();

        // A second file, with a login that is already waiting.
        assert!(stage(d, vec![login("https://a.test/", "me", "x"), login("https://b.test", "", "two")]));
        assert_eq!(apply(d).unwrap(), "Passwords imported: 2. Already saved here: 1.");
        assert!(!d.join(STAGED).exists() && apply(d).is_none(), "once");
        let cipher = store_key(&engine).unwrap();
        let rows: Vec<(String, Vec<u8>)> = db
            .prepare("SELECT signon_realm, password_value FROM logins ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows[0].0, "https://a.test/");
        assert_eq!(open(&cipher, &rows[0].1).unwrap(), b"secret-one", "the first one stays");
        assert_eq!(open(&cipher, &rows[1].1).unwrap(), b"two");

        // Export: also while the engine holds the store.
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let want = vec![login("https://a.test/", "me", "secret-one"), login("https://b.test/", "", "two")];
        assert_eq!(saved(d).unwrap(), (want, 0));
        db.execute_batch("COMMIT").unwrap();

        // Passwords in a format we don't know: nothing is written.
        db.execute("UPDATE logins SET password_value = x'76323000112233'", []).unwrap();
        assert!(stage(d, vec![login("https://c.test/", "me", "three")]));
        assert!(apply(d).unwrap().contains("new format"));
        let n: i64 = db.query_row("SELECT count(*) FROM logins", [], |r| r.get(0)).unwrap();
        assert_eq!((n, d.join(STAGED).exists()), (2, false));
        assert_eq!(saved(d).unwrap(), (vec![], 2), "not readable: counted, not left out silently");
        forget(d);
        assert!(!d.join(BACKUP).exists());
    }
}
