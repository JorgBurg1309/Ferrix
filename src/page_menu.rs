// SPDX-License-Identifier: GPL-3.0-or-later
//! The right-click menu of web pages: what WebView2 reports about the click (`Request`)
//! and the Ferrix menu built from it (`build`). Items that WebView2 can do itself (save as,
//! copy image, inspect, spelling suggestions...) are passed back to it by command id.

use crate::window::TabId;

/// What was right-clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Page,
    Image,
    SelectedText,
    Audio,
    Video,
}

/// A menu item WebView2 offers for the click.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeItem {
    /// Stable name (e.g. "saveAs", "copy", "inspectElement"); spelling suggestions and
    /// other unnamed items have an empty or unknown name.
    pub name: String,
    pub label: String,
    pub id: i32,
    pub enabled: bool,
    pub separator: bool,
    /// Check box items (loop, show controls): whether it is ticked.
    pub checked: bool,
}

/// A right-click in a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub tab: TabId,
    /// Where the click was, in physical pixels relative to the page's webview.
    pub x: i32,
    pub y: i32,
    pub target: Target,
    pub editable: bool,
    pub link: Option<String>,
    /// Image / video / audio address.
    pub source: Option<String>,
    pub selection: Option<String>,
    pub native: Vec<NativeItem>,
}

/// One row of the menu.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Item {
        /// What to do: "native:<id>" (hand back to WebView2) or a Ferrix action.
        action: String,
        label: String,
        icon: &'static str,
        key: &'static str,
        enabled: bool,
    },
    Separator,
}

impl Entry {
    fn item(action: impl Into<String>, label: impl Into<String>, icon: &'static str) -> Entry {
        Entry::Item {
            action: action.into(),
            label: label.into(),
            icon,
            key: "",
            enabled: true,
        }
    }

    fn key(mut self, k: &'static str) -> Entry {
        if let Entry::Item { key, .. } = &mut self {
            *key = k;
        }
        self
    }

    fn enabled(mut self, on: bool) -> Entry {
        if let Entry::Item { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    pub fn json(&self) -> serde_json::Value {
        match self {
            Entry::Separator => serde_json::json!({ "sep": true }),
            Entry::Item {
                action,
                label,
                icon,
                key,
                enabled,
            } => serde_json::json!({
                "action": action, "label": label, "icon": icon, "key": key, "enabled": enabled,
            }),
        }
    }
}

/// Native items Ferrix never shows (services of the engine's vendor, or features
/// Ferrix offers differently).
const HIDDEN_NATIVE: &[&str] = &[
    "share",
    "webCapture",
    "readAloud",
    "translate",
    "createQrCode",
    "openLinkInNewWindow",
    "openImageInNewWindow",
    "saveLinkAs",
    "copyLinkToHighlight",
    // A submenu: Ferrix menus are one level.
    "moreTools",
    "other",
];

/// The longest selected text quoted in "Search for ...".
const QUOTE_MAX: usize = 32;

/// Shorten selected text for a menu label.
pub fn quote(text: &str) -> String {
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= QUOTE_MAX {
        t
    } else {
        let cut: String = t.chars().take(QUOTE_MAX - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

fn native<'a>(req: &'a Request, name: &str) -> Option<&'a NativeItem> {
    req.native.iter().find(|n| n.name == name)
}

/// A native command as a Ferrix row (with Ferrix's label and icon); disabled when the
/// engine does not offer it for this click.
fn native_row(req: &Request, name: &str, label: &str, icon: &'static str) -> Entry {
    match native(req, name) {
        Some(n) => Entry::item(format!("native:{}", n.id), label, icon).enabled(n.enabled),
        None => Entry::item(format!("missing:{name}"), label, icon).enabled(false),
    }
}

/// A native on/off command (loop, show controls) with a tick when it is on.
fn native_toggle(req: &Request, name: &str, label: &str) -> Option<Entry> {
    native(req, name).map(|n| {
        Entry::item(
            format!("native:{}", n.id),
            label,
            if n.checked { "check" } else { "" },
        )
        .enabled(n.enabled)
    })
}

/// The video / audio part of the menu.
fn media_menu(req: &Request, out: &mut Vec<Entry>) {
    let video = req.target == Target::Video;
    let kind = if video { "video" } else { "audio" };
    if video {
        // The runtime spells the command name wrong; accept both spellings.
        let pip = native(req, "pictureInPicture").or_else(|| native(req, "pictureInPciture"));
        out.push(match pip {
            Some(n) => Entry::item(format!("native:{}", n.id), "Picture in picture", "pip")
                .enabled(n.enabled),
            None => Entry::item("pictureInPicture", "Picture in picture", "pip"),
        });
    }
    out.extend(native_toggle(req, "loop", "Loop"));
    out.extend(native_toggle(req, "showAllControls", "Show controls"));
    sep(out);
    if req
        .source
        .as_deref()
        .is_some_and(|s| s.starts_with("http://") || s.starts_with("https://"))
    {
        out.push(Entry::item(
            "openMediaTab",
            format!("Open {kind} in new tab"),
            "external",
        ));
    }
    out.push(native_row(
        req,
        "saveMediaAs",
        &format!("Save {kind} as…"),
        "download",
    ));
    if native(req, "copyLink").is_some() {
        out.push(native_row(
            req,
            "copyLink",
            &format!("Copy {kind} address"),
            "link",
        ));
    }
}

/// Keyboard hint for the engine's text editing commands.
fn edit_key(name: &str) -> &'static str {
    match name {
        "undo" => "Ctrl+Z",
        "redo" => "Ctrl+Y",
        "cut" => "Ctrl+X",
        "copy" => "Ctrl+C",
        "paste" => "Ctrl+V",
        "pasteAndMatchStyle" => "Ctrl+Shift+V",
        "selectAll" => "Ctrl+A",
        _ => "",
    }
}

/// Add a separator unless the menu is empty or already ends with one.
fn sep(out: &mut Vec<Entry>) {
    if out.last().is_some_and(|e| *e != Entry::Separator) {
        out.push(Entry::Separator);
    }
}

/// The menu for a right-click. `private`: the tab is in a private window (no "open in
/// private window" then).
pub fn build(
    req: &Request,
    engine: &str,
    can_back: bool,
    can_forward: bool,
    private: bool,
) -> Vec<Entry> {
    let mut out = Vec::new();
    if req.editable {
        // Text fields: the engine's own items (spelling suggestions, undo, cut, copy,
        // paste, select all...) in its order, without vendor extras.
        for n in &req.native {
            if n.separator {
                sep(&mut out);
            } else if !HIDDEN_NATIVE.contains(&n.name.as_str())
                && n.name != "inspectElement"
                && !n.label.is_empty()
            {
                out.push(
                    Entry::item(format!("native:{}", n.id), n.label.replace('&', ""), "")
                        .key(edit_key(&n.name))
                        .enabled(n.enabled),
                );
            }
        }
        sep(&mut out);
        out.push(native_row(req, "inspectElement", "Inspect", "code").key("F12"));
        return out;
    }
    if req.link.is_some() {
        out.push(Entry::item(
            "openLinkTab",
            "Open link in new tab",
            "external",
        ));
        out.push(Entry::item(
            "openLinkWindow",
            "Open link in new window",
            "window",
        ));
        if !private {
            out.push(Entry::item(
                "openLinkPrivate",
                "Open link in private window",
                "private",
            ));
        }
        sep(&mut out);
        out.push(native_row(
            req,
            "copyLinkLocation",
            "Copy link address",
            "link",
        ));
    }
    if matches!(req.target, Target::Video | Target::Audio) {
        sep(&mut out);
        media_menu(req, &mut out);
    }
    if req.target == Target::Image && req.source.is_some() {
        sep(&mut out);
        out.push(Entry::item(
            "openImageTab",
            "Open image in new tab",
            "external",
        ));
        out.push(native_row(req, "saveImageAs", "Save image as…", "download"));
        out.push(native_row(req, "copyImage", "Copy image", "copy"));
        out.push(native_row(
            req,
            "copyImageLocation",
            "Copy image address",
            "link",
        ));
    }
    if let Some(sel) = req.selection.as_deref().filter(|s| !s.trim().is_empty()) {
        sep(&mut out);
        out.push(native_row(req, "copy", "Copy", "copy").key("Ctrl+C"));
        out.push(Entry::item(
            "searchSelection",
            format!("Search {engine} for “{}”", quote(sel)),
            "search",
        ));
    }
    if out.is_empty() {
        // The page itself.
        out.push(
            Entry::item("back", "Back", "back")
                .key("Alt+Left")
                .enabled(can_back),
        );
        out.push(
            Entry::item("forward", "Forward", "forward")
                .key("Alt+Right")
                .enabled(can_forward),
        );
        out.push(Entry::item("reload", "Reload", "reload").key("Ctrl+R"));
        sep(&mut out);
        out.push(native_row(req, "saveAs", "Save page as…", "download"));
        out.push(native_row(req, "print", "Print…", "print").key("Ctrl+P"));
        sep(&mut out);
        out.push(Entry::item("viewSource", "View page source", "file").key("Ctrl+U"));
    }
    sep(&mut out);
    out.push(native_row(req, "inspectElement", "Inspect", "code").key("F12"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(name: &str, id: i32) -> NativeItem {
        NativeItem {
            name: name.into(),
            label: name.into(),
            id,
            enabled: true,
            separator: false,
            checked: false,
        }
    }

    fn sep_item() -> NativeItem {
        NativeItem {
            name: String::new(),
            label: String::new(),
            id: 0,
            enabled: true,
            separator: true,
            checked: false,
        }
    }

    fn req(target: Target) -> Request {
        Request {
            tab: 1,
            x: 0,
            y: 0,
            target,
            editable: false,
            link: None,
            source: None,
            selection: None,
            native: vec![
                n("back", 1),
                n("reload", 2),
                n("saveAs", 3),
                n("print", 4),
                n("share", 5),
                n("inspectElement", 6),
            ],
        }
    }

    fn actions(m: &[Entry]) -> Vec<String> {
        m.iter()
            .map(|e| match e {
                Entry::Separator => "-".to_string(),
                Entry::Item {
                    action, enabled, ..
                } => {
                    if *enabled {
                        action.clone()
                    } else {
                        format!("({action})")
                    }
                }
            })
            .collect()
    }

    #[test]
    fn page_menu() {
        let m = build(&req(Target::Page), "DuckDuckGo", false, true, false);
        assert_eq!(
            actions(&m),
            vec![
                "(back)",
                "forward",
                "reload",
                "-",
                "native:3",
                "native:4",
                "-",
                "viewSource",
                "-",
                "native:6"
            ]
        );
    }

    #[test]
    fn link_menu() {
        let mut r = req(Target::Page);
        r.link = Some("https://a.test/".into());
        let m = build(&r, "DuckDuckGo", true, true, false);
        assert_eq!(
            actions(&m),
            vec![
                "openLinkTab",
                "openLinkWindow",
                "openLinkPrivate",
                "-",
                "(missing:copyLinkLocation)",
                "-",
                "native:6"
            ]
        );
        let m = build(&r, "DuckDuckGo", true, true, true);
        assert!(!actions(&m).contains(&"openLinkPrivate".to_string()));
    }

    #[test]
    fn image_and_selection_menu() {
        let mut r = req(Target::Image);
        r.source = Some("https://a.test/i.png".into());
        r.native.push(n("copyImage", 9));
        let m = build(&r, "DuckDuckGo", true, true, false);
        assert_eq!(
            actions(&m),
            vec![
                "openImageTab",
                "(missing:saveImageAs)",
                "native:9",
                "(missing:copyImageLocation)",
                "-",
                "native:6"
            ]
        );
        let mut r = req(Target::SelectedText);
        r.selection = Some("  rust   browsers  ".into());
        r.native.push(n("copy", 7));
        let m = build(&r, "Bing", true, true, false);
        assert_eq!(
            actions(&m),
            vec!["native:7", "searchSelection", "-", "native:6"]
        );
        let Entry::Item { label, .. } = &m[1] else {
            panic!()
        };
        assert_eq!(label, "Search Bing for “rust browsers”");
    }

    #[test]
    fn video_menu() {
        let mut r = req(Target::Video);
        r.source = Some("https://a.test/v.mp4".into());
        r.native = vec![
            n("loop", 30),
            n("showAllControls", 31),
            n("saveMediaAs", 32),
            n("copyLink", 33),
            n("pictureInPciture", 34),
            n("inspectElement", 6),
        ];
        r.native[0].checked = true;
        let m = build(&r, "DuckDuckGo", true, true, false);
        assert_eq!(
            actions(&m),
            vec![
                "native:34",
                "native:30",
                "native:31",
                "-",
                "openMediaTab",
                "native:32",
                "native:33",
                "-",
                "native:6"
            ]
        );
        let Entry::Item { icon, label, .. } = &m[1] else {
            panic!()
        };
        assert_eq!((*icon, label.as_str()), ("check", "Loop"));
        let Entry::Item { label, .. } = &m[5] else {
            panic!()
        };
        assert_eq!(label, "Save video as…");
    }

    #[test]
    fn video_menu_without_native_pip_uses_script() {
        // A stream (no address) in an engine without the native command.
        let r = req(Target::Video);
        let m = build(&r, "DuckDuckGo", true, true, false);
        assert_eq!(
            actions(&m),
            vec![
                "pictureInPicture",
                "-",
                "(missing:saveMediaAs)",
                "-",
                "native:6"
            ]
        );
    }

    #[test]
    fn audio_menu_has_no_pip() {
        let mut r = req(Target::Audio);
        r.native = vec![n("saveMediaAs", 32), n("inspectElement", 6)];
        let m = build(&r, "DuckDuckGo", true, true, false);
        assert_eq!(actions(&m), vec!["native:32", "-", "native:6"]);
        let Entry::Item { label, .. } = &m[0] else {
            panic!()
        };
        assert_eq!(label, "Save audio as…");
    }

    #[test]
    fn editable_menu_passes_native_items() {
        let mut r = req(Target::Page);
        r.editable = true;
        r.native = vec![
            n("spellCheck", 20),
            sep_item(),
            n("undo", 21),
            sep_item(),
            sep_item(),
            n("paste", 22),
            n("share", 23),
            n("moreTools", 24),
            n("inspectElement", 6),
        ];
        let m = build(&r, "DuckDuckGo", true, true, false);
        assert_eq!(
            actions(&m),
            vec![
                "native:20",
                "-",
                "native:21",
                "-",
                "native:22",
                "-",
                "native:6"
            ]
        );
    }

    #[test]
    fn quotes_are_short() {
        assert_eq!(quote("a\n b"), "a b");
        let long = "x".repeat(50);
        let q = quote(&long);
        assert_eq!(q.chars().count(), QUOTE_MAX);
        assert!(q.ends_with('…'));
    }
}
