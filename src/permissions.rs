// SPDX-License-Identifier: GPL-3.0-or-later
//! Site permissions (camera, microphone, location, notifications, clipboard, ...): the
//! user's decisions per origin, persisted in `permissions.json` (memory only in private
//! windows). Requests without a decision are asked with a prompt.

use crate::storage::Storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PERMISSIONS_FILE: &str = "permissions.json";

/// What a site asks for (WebView2's `COREWEBVIEW2_PERMISSION_KIND`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Microphone,
    Camera,
    Location,
    Notifications,
    Sensors,
    Clipboard,
    AutomaticDownloads,
    Files,
    Autoplay,
    LocalFonts,
    Midi,
    WindowManagement,
    Other,
}

impl Kind {
    pub fn from_webview2(kind: i32) -> Kind {
        match kind {
            1 => Kind::Microphone,
            2 => Kind::Camera,
            3 => Kind::Location,
            4 => Kind::Notifications,
            5 => Kind::Sensors,
            6 => Kind::Clipboard,
            7 => Kind::AutomaticDownloads,
            8 => Kind::Files,
            9 => Kind::Autoplay,
            10 => Kind::LocalFonts,
            11 => Kind::Midi,
            12 => Kind::WindowManagement,
            _ => Kind::Other,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Kind::Microphone => "microphone",
            Kind::Camera => "camera",
            Kind::Location => "location",
            Kind::Notifications => "notifications",
            Kind::Sensors => "sensors",
            Kind::Clipboard => "clipboard",
            Kind::AutomaticDownloads => "automatic-downloads",
            Kind::Files => "files",
            Kind::Autoplay => "autoplay",
            Kind::LocalFonts => "local-fonts",
            Kind::Midi => "midi",
            Kind::WindowManagement => "window-management",
            Kind::Other => "other",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        ALL.iter().copied().find(|k| k.id() == id)
    }

    /// Name in settings ("Camera").
    pub fn label(self) -> &'static str {
        match self {
            Kind::Microphone => "Microphone",
            Kind::Camera => "Camera",
            Kind::Location => "Location",
            Kind::Notifications => "Notifications",
            Kind::Sensors => "Motion sensors",
            Kind::Clipboard => "Clipboard",
            Kind::AutomaticDownloads => "Automatic downloads",
            Kind::Files => "Files and folders",
            Kind::Autoplay => "Autoplay",
            Kind::LocalFonts => "Fonts",
            Kind::Midi => "MIDI devices",
            Kind::WindowManagement => "Window management",
            Kind::Other => "Other",
        }
    }

    /// What the prompt says the site wants to do ("Use your camera").
    pub fn ask(self) -> &'static str {
        match self {
            Kind::Microphone => "Use your microphone",
            Kind::Camera => "Use your camera",
            Kind::Location => "Know your location",
            Kind::Notifications => "Show notifications",
            Kind::Sensors => "Use motion sensors",
            Kind::Clipboard => "See text and images copied to the clipboard",
            Kind::AutomaticDownloads => "Download multiple files",
            Kind::Files => "Edit files and folders on your device",
            Kind::Autoplay => "Play media automatically",
            Kind::LocalFonts => "Use the fonts on your device",
            Kind::Midi => "Fully control MIDI devices",
            Kind::WindowManagement => "Manage windows on all your displays",
            Kind::Other => "Use a device feature",
        }
    }

    /// Icon name (ui/icons.js).
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Microphone => "mic",
            Kind::Camera => "camera",
            Kind::Location => "location",
            Kind::Notifications => "bell",
            Kind::Clipboard => "copy",
            Kind::AutomaticDownloads => "download",
            Kind::Files => "folder",
            _ => "info",
        }
    }
}

const ALL: [Kind; 13] = [
    Kind::Microphone,
    Kind::Camera,
    Kind::Location,
    Kind::Notifications,
    Kind::Sensors,
    Kind::Clipboard,
    Kind::AutomaticDownloads,
    Kind::Files,
    Kind::Autoplay,
    Kind::LocalFonts,
    Kind::Midi,
    Kind::WindowManagement,
    Kind::Other,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Block,
}

/// The origin a permission belongs to ("https://example.com", with a non-default port);
/// None for addresses that are not web pages.
pub fn origin_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let origin = u.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Permissions {
    /// origin -> permission -> decision
    sites: BTreeMap<String, BTreeMap<Kind, Decision>>,
}

impl Permissions {
    pub fn load(storage: &Storage) -> Permissions {
        storage.load(PERMISSIONS_FILE)
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(PERMISSIONS_FILE, self) {
            eprintln!("[permissions] save failed: {e}");
        }
    }

    /// What private windows start with: the blocks only (an "allow" is not carried
    /// into a private session).
    pub fn blocks_only(&self) -> Permissions {
        let sites = self
            .sites
            .iter()
            .filter_map(|(o, m)| {
                let m: BTreeMap<Kind, Decision> = m
                    .iter()
                    .filter(|(_, d)| **d == Decision::Block)
                    .map(|(k, d)| (*k, *d))
                    .collect();
                (!m.is_empty()).then(|| (o.clone(), m))
            })
            .collect();
        Permissions { sites }
    }

    pub fn get(&self, origin: &str, kind: Kind) -> Option<Decision> {
        self.sites.get(origin)?.get(&kind).copied()
    }

    /// Remember a decision (None: forget it, ask again next time).
    pub fn set(&mut self, origin: &str, kind: Kind, decision: Option<Decision>) {
        match decision {
            Some(d) => {
                self.sites
                    .entry(origin.to_string())
                    .or_default()
                    .insert(kind, d);
            }
            None => {
                if let Some(m) = self.sites.get_mut(origin) {
                    m.remove(&kind);
                    if m.is_empty() {
                        self.sites.remove(origin);
                    }
                }
            }
        }
    }

    /// Forget everything about a site.
    pub fn clear_site(&mut self, origin: &str) {
        self.sites.remove(origin);
    }

    /// For the settings page: [{origin, items: [{kind, label, decision}]}].
    pub fn json(&self) -> serde_json::Value {
        serde_json::Value::Array(
            self.sites
                .iter()
                .map(|(o, m)| {
                    serde_json::json!({
                        "origin": o,
                        "items": m.iter().map(|(k, d)| serde_json::json!({
                            "kind": k.id(), "label": k.label(), "icon": k.icon(),
                            "decision": match d { Decision::Allow => "allow", Decision::Block => "block" },
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_util::TempDir;

    #[test]
    fn origins() {
        assert_eq!(
            origin_of("https://www.a.test/x?y").as_deref(),
            Some("https://www.a.test")
        );
        assert_eq!(
            origin_of("http://localhost:8765/p").as_deref(),
            Some("http://localhost:8765")
        );
        assert_eq!(
            origin_of("https://a.test:443/").as_deref(),
            Some("https://a.test")
        );
        assert_eq!(origin_of("file:///C:/x"), None);
        assert_eq!(origin_of("about:blank"), None);
    }

    #[test]
    fn decisions_set_forget_and_persist() {
        let dir = TempDir::new("perm");
        let storage = Storage::on_disk(&dir.0);
        let mut p = Permissions::default();
        assert_eq!(p.get("https://a.test", Kind::Camera), None);
        p.set("https://a.test", Kind::Camera, Some(Decision::Allow));
        p.set("https://a.test", Kind::Location, Some(Decision::Block));
        p.set("https://b.test", Kind::Notifications, Some(Decision::Allow));
        assert_eq!(p.get("https://a.test", Kind::Camera), Some(Decision::Allow));
        p.save(&storage);
        let q = Permissions::load(&storage);
        assert_eq!(q, p);
        let private = p.blocks_only();
        assert_eq!(private.get("https://a.test", Kind::Camera), None);
        assert_eq!(
            private.get("https://a.test", Kind::Location),
            Some(Decision::Block)
        );
        assert_eq!(private.get("https://b.test", Kind::Notifications), None);
        p.set("https://b.test", Kind::Notifications, None);
        assert_eq!(p.json().as_array().unwrap().len(), 1, "empty site dropped");
        p.clear_site("https://a.test");
        assert_eq!(p, Permissions::default());
    }

    #[test]
    fn kinds_map_and_round_trip() {
        assert_eq!(Kind::from_webview2(2), Kind::Camera);
        assert_eq!(Kind::from_webview2(6), Kind::Clipboard);
        assert_eq!(Kind::from_webview2(99), Kind::Other);
        for k in ALL {
            assert_eq!(Kind::from_id(k.id()), Some(k));
        }
    }
}

/// A request waiting for the user's answer in a window's prompt.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    /// WebView2 request ids (several requests of a page for the same thing share a prompt).
    pub ids: Vec<u64>,
    pub tab: crate::window::TabId,
    pub origin: String,
    pub kind: Kind,
}

/// Add a request to a queue, joining a waiting one for the same tab, origin and kind.
pub fn enqueue(queue: &mut std::collections::VecDeque<Pending>, p: Pending) {
    match queue
        .iter_mut()
        .find(|q| q.tab == p.tab && q.origin == p.origin && q.kind == p.kind)
    {
        Some(q) => q.ids.extend(p.ids),
        None => queue.push_back(p),
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn same_request_shares_a_prompt() {
        let mut q = std::collections::VecDeque::new();
        let p = |id, tab, kind| Pending {
            ids: vec![id],
            tab,
            origin: "https://a.test".into(),
            kind,
        };
        enqueue(&mut q, p(1, 1, Kind::Location));
        enqueue(&mut q, p(2, 1, Kind::Location));
        enqueue(&mut q, p(3, 1, Kind::Camera));
        enqueue(&mut q, p(4, 2, Kind::Location));
        assert_eq!(q.len(), 3);
        assert_eq!(q[0].ids, vec![1, 2]);
    }
}
