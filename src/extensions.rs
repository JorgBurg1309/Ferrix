// SPDX-License-Identifier: GPL-3.0-or-later
//! Unpacked browser extensions (ferrix://extensions). The engine stores the installed
//! extensions in the profile; Ferrix remembers which folder each came from so the page can show the
//! manifest's version and description and open the extension's options page.

use serde_json::Value;
use std::path::Path;

/// What the extensions page shows about a folder's manifest.json.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    /// Options page path inside the extension ("options.html"), if any.
    pub options: Option<String>,
}

/// Read and check a manifest. Err explains what is wrong, in words for the page.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let text = text.trim_start_matches('\u{feff}');
    let v: Value =
        serde_json::from_str(text).map_err(|e| format!("manifest.json is not valid JSON ({e})"))?;
    let mv = v.get("manifest_version").and_then(Value::as_u64);
    if !matches!(mv, Some(2 | 3)) {
        return Err("manifest.json needs \"manifest_version\": 3 (or 2)".into());
    }
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .ok_or("manifest.json has no \"name\"")?;
    let version = v
        .get("version")
        .and_then(Value::as_str)
        .ok_or("manifest.json has no \"version\"")?;
    let description = v
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let options = v
        .get("options_ui")
        .and_then(|o| o.get("page"))
        .or_else(|| v.get("options_page"))
        .and_then(Value::as_str)
        .map(|p| p.trim_start_matches('/').to_string());
    Ok(Manifest {
        name: name.trim().to_string(),
        version: version.to_string(),
        // Localized strings ("__MSG_x__") are not resolved; show nothing rather than the key.
        description: if description.starts_with("__MSG_") {
            String::new()
        } else {
            description.to_string()
        },
        options,
    })
}

/// Check a folder before handing it to the engine.
pub fn check_folder(dir: &Path) -> Result<Manifest, String> {
    if !dir.is_dir() {
        return Err("That folder does not exist".into());
    }
    let text = std::fs::read_to_string(dir.join("manifest.json")).map_err(|_| {
        "That folder has no manifest.json; pick the folder of an unpacked extension".to_string()
    })?;
    parse_manifest(&text)
}

/// The address of a page inside an installed extension.
pub fn page_url(id: &str, page: &str) -> String {
    format!("extension://{id}/{}", page.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_manifest() {
        let m = parse_manifest(
            r#"{"manifest_version":3,"name":" Hello ","version":"1.2","description":"Says hi",
                "options_ui":{"page":"/opts.html"}}"#,
        )
        .unwrap();
        assert_eq!(
            m,
            Manifest {
                name: "Hello".into(),
                version: "1.2".into(),
                description: "Says hi".into(),
                options: Some("opts.html".into())
            }
        );
        let m = parse_manifest(
            "\u{feff}{\"manifest_version\":2,\"name\":\"A\",\"version\":\"1\",\"options_page\":\"o.html\",\"description\":\"__MSG_desc__\"}",
        )
        .unwrap();
        assert_eq!(m.options.as_deref(), Some("o.html"));
        assert_eq!(m.description, "");
    }

    #[test]
    fn bad_manifests() {
        assert!(parse_manifest("{").unwrap_err().contains("not valid JSON"));
        assert!(
            parse_manifest(r#"{"name":"A","version":"1"}"#)
                .unwrap_err()
                .contains("manifest_version")
        );
        assert!(
            parse_manifest(r#"{"manifest_version":3,"version":"1"}"#)
                .unwrap_err()
                .contains("name")
        );
        assert!(
            parse_manifest(r#"{"manifest_version":3,"name":"A"}"#)
                .unwrap_err()
                .contains("version")
        );
    }

    #[test]
    fn folders_and_urls() {
        assert!(check_folder(Path::new(r"C:\no\such\folder")).is_err());
        let dir = std::env::temp_dir().join(format!("ferrix-ext-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(check_folder(&dir).unwrap_err().contains("manifest.json"));
        std::fs::write(
            dir.join("manifest.json"),
            r#"{"manifest_version":3,"name":"T","version":"0.1"}"#,
        )
        .unwrap();
        assert_eq!(check_folder(&dir).unwrap().name, "T");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(page_url("abc", "/o.html"), "extension://abc/o.html");
    }
}
