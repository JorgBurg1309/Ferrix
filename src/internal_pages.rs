// SPDX-License-Identifier: GPL-3.0-or-later
//! Serves the built-in `ferrix://` pages (embedded in the binary) through a wry
//! custom protocol. Pages fetch their data over IPC, so this handler is a
//! pure static-asset server and needs no access to browser state.

use std::borrow::Cow;
use wry::http::{Request, Response, StatusCode, header};

pub const THEME_CSS: &str = include_str!("../ui/theme.css");
pub const ICONS_JS: &str = include_str!("../ui/icons.js");
pub const LOGO_SVG: &str = include_str!("../assets/logo/ferrix.svg");
/// The logo drawn for 24 px and smaller (bolder waves, no highlight).
pub const LOGO_SMALL_SVG: &str = include_str!("../assets/logo/ferrix-small.svg");
const COMMON_CSS: &str = include_str!("../ui/pages/common.css");
const COMMON_JS: &str = include_str!("../ui/pages/common.js");
const NEWTAB: &str = include_str!("../ui/pages/newtab.html");
/// The new tab page's "Sunset" background (copper sun over teal waves).
const SUNSET_SVG: &str = include_str!("../assets/newtab/sunset.svg");

/// The new tab page with its Sunset scene inline (vector: sharp at every display scale).
fn newtab_html() -> &'static str {
    static DOC: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DOC.get_or_init(|| NEWTAB.replacen("<!--@SUNSET@-->", &sunset_svg(), 1))
}

/// The scene as image layers (Servo draws SVG only as images, not inline `<svg>`): sky, sun and
/// glint in one, then each wave layer on its own (`wave w1`..`w3`, they drift). A wave image is
/// 80 units wider on each side (the paths reach x -80..1680) so a drifting wave never shows its end,
/// and stretches with its box (newtab.html widens it on wide screens).
fn sunset_svg() -> String {
    // A warm glint instead of the artwork's white: muted in dark mode, white turns a cold gray.
    let svg = inline_svg(SUNSET_SVG).replace("#FFFFFF", "#F7D9C0");
    let head_end = svg.find('>').map_or(0, |i| i + 1);
    let head = &svg[..head_end];
    let (mut base, mut waves) = (String::new(), Vec::new());
    for line in svg[head_end..].lines().map(str::trim) {
        if line.starts_with("<path") {
            waves.push(line);
        } else if !line.is_empty() && !line.starts_with("</svg") {
            base.push_str(line);
        }
    }
    let img = |class: &str, head: &str, body: &str| {
        format!(
            r#"<img class="{class}" alt="" src="data:image/svg+xml,{}">"#,
            svg_data(&format!("{head}{body}</svg>"))
        )
    };
    let wave_head = head
        .replacen(
            r#"viewBox="0 0 1600 900""#,
            r#"viewBox="-80 0 1760 900""#,
            1,
        )
        .replacen("xMidYMax slice", "none", 1);
    let mut out = img("layer", head, &base);
    for (n, path) in waves.iter().enumerate() {
        out.push_str(&img(&format!("layer wave w{}", n + 1), &wave_head, path));
    }
    out
}

/// The new tab background setting (`set_newtab_look`): bit 1 Sunset, bit 2 animated.
static NEWTAB_LOOK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(3);

/// The new tab background the settings ask for; pages served from now on start with it.
pub fn set_newtab_look(sunset: bool, animated: bool) {
    NEWTAB_LOOK.store(
        u8::from(sunset) | (u8::from(animated) << 1),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The `<html>` class the new tab page starts with, so its first frame already has the right
/// background in either engine: "sunset" (and "still" when not animated); none in private
/// windows, which keep their own look.
fn newtab_class(private: bool) -> &'static str {
    let look = NEWTAB_LOOK.load(std::sync::atomic::Ordering::Relaxed);
    match (private, look & 1 != 0, look & 2 != 0) {
        (true, _, _) | (false, false, _) => "",
        (false, true, true) => "sunset",
        (false, true, false) => "sunset still",
    }
}

fn with_newtab_class(html: &str, private: bool) -> String {
    match newtab_class(private) {
        "" => html.to_string(),
        c => html.replacen("<html>", &format!(r#"<html class="{c}">"#), 1),
    }
}
const HISTORY: &str = include_str!("../ui/pages/history.html");
const BOOKMARKS: &str = include_str!("../ui/pages/bookmarks.html");
const DOWNLOADS: &str = include_str!("../ui/pages/downloads.html");
const DEVICES: &str = include_str!("../ui/pages/devices.html");
const SETTINGS: &str = include_str!("../ui/pages/settings.html");
const SHORTCUTS: &str = include_str!("../ui/pages/shortcuts.html");
const EXTENSIONS: &str = include_str!("../ui/pages/extensions.html");
const ENGINES: &str = include_str!("../ui/pages/engines.html");
const LICENSES: &str = include_str!("../ui/pages/licenses.html");

/// ferrix://licenses: Ferrix's license (GPL-3.0-or-later) in full, then the third-party notices.
fn licenses_html() -> &'static str {
    static DOC: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DOC.get_or_init(|| {
        let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        LICENSES
            .replacen("<!--@VERSION@-->", env!("CARGO_PKG_VERSION"), 1)
            .replacen("<!--@GPL@-->", &esc(include_str!("../LICENSE")), 1)
            .replacen("<!--@NOTICES@-->", &esc(include_str!("../THIRD-PARTY-LICENSES")), 1)
    })
}

/// Look up an asset by (page host, path). Returns (mime, body).
pub fn asset(page: &str, path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/_rb/common.css" => return Some(("text/css", COMMON_CSS)),
        "/_rb/common.js" => return Some(("text/javascript", COMMON_JS)),
        "/_rb/theme.css" => return Some(("text/css", THEME_CSS)),
        "/_rb/icons.js" => return Some(("text/javascript", ICONS_JS)),
        "/_rb/logo.svg" => return Some(("image/svg+xml", LOGO_SVG)),
        "/_rb/logo-small.svg" => return Some(("image/svg+xml", LOGO_SMALL_SVG)),
        _ => {}
    }
    if path != "/" && !path.is_empty() && path != "/index.html" {
        return None;
    }
    let html = match page {
        "newtab" => newtab_html(),
        "history" => HISTORY,
        "bookmarks" => BOOKMARKS,
        "downloads" => DOWNLOADS,
        "devices" => DEVICES,
        "settings" => SETTINGS,
        "shortcuts" => SHORTCUTS,
        "extensions" => EXTENSIONS,
        "engines" => ENGINES,
        "licenses" => licenses_html(),
        _ => return None,
    };
    Some(("text/html", html))
}

/// The requests a Ferrix page sends while it loads that Ferrix answers at once (no waiting on
/// WebView2 or the network), exactly as the page sends them. For Servo their answers go into the
/// document itself (`servo_document`), so the page draws without a round trip.
#[cfg_attr(not(feature = "servo-engine"), allow(dead_code))]
pub fn initial_requests(page: &str) -> &'static [&'static str] {
    match page {
        // The shortcuts page asks for the new tab data only to receive the theme.
        "newtab" | "shortcuts" => &[r#"{"cmd":"newtab.data"}"#],
        "settings" => &[r#"{"cmd":"settings.get"}"#],
        "history" => &[
            r#"{"cmd":"history.query","query":""}"#,
            r#"{"cmd":"history.closed"}"#,
        ],
        "bookmarks" => &[r#"{"cmd":"bookmarks.list"}"#],
        "downloads" => &[r#"{"cmd":"downloads.list"}"#],
        "devices" => &[r#"{"cmd":"sync.get"}"#],
        "engines" => &[r#"{"cmd":"engines.get"}"#],
        _ => &[],
    }
}

#[cfg_attr(not(feature = "servo-engine"), allow(dead_code))]
const ASSET_LINKS: &str = r#"<link rel="stylesheet" href="/_rb/theme.css"><link rel="stylesheet" href="/_rb/common.css">"#;
#[cfg_attr(not(feature = "servo-engine"), allow(dead_code))]
const ASSET_SCRIPTS: &str =
    r#"<script src="/_rb/icons.js"></script><script src="/_rb/common.js"></script>"#;

thread_local! {
    /// Built Servo documents by page (the static part; built on first use).
    static SERVO_DOCS: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<str>>> =
        std::cell::RefCell::default();
}

/// A Ferrix page as one self-contained document for Servo: the theme, shared styles and scripts
/// and the logo inline (each separate file would be another request through Servo's network
/// thread and Ferrix's main thread), and `initial` - a JSON array of `{req, replies}`, the
/// answers to the page's first requests - in `<script type="application/json"
/// id="initial-data">`, which common.js answers those requests from. None for an unknown page.
#[cfg_attr(not(feature = "servo-engine"), allow(dead_code))]
pub fn servo_document(page: &str, initial: &str) -> Option<String> {
    let base = SERVO_DOCS.with(|docs| {
        if let Some(d) = docs.borrow().get(page) {
            return Some(d.clone());
        }
        let Some(("text/html", html)) = asset(page, "/") else {
            return None;
        };
        let logo = format!("data:image/svg+xml,{}", svg_data(LOGO_SVG));
        let d: std::rc::Rc<str> = html
            .replacen(
                ASSET_LINKS,
                &format!("<style>{THEME_CSS}</style><style>{COMMON_CSS}</style>"),
                1,
            )
            .replacen(
                ASSET_SCRIPTS,
                &format!("<script>/*@MOTION@*/{ICONS_JS}</script><!--@INITIAL@--><script>{COMMON_JS}</script>"),
                1,
            )
            .replace(r#"src="/_rb/logo.svg""#, &format!(r#"src="{logo}" data-logo"#))
            .into();
        docs.borrow_mut().insert(page.to_string(), d.clone());
        Some(d)
    })?;
    // `<` never appears in JSON outside strings, so this keeps it valid and keeps "</script>"
    // in a title or URL from ending the element.
    let data = initial.replace('<', "\\u003c");
    let base = if page == "newtab" {
        // Private windows always use WebView2.
        with_newtab_class(&base, false)
    } else {
        base.to_string()
    };
    Some(
        base.replacen(
            "/*@MOTION@*/",
            &motion_prelude(crate::frame::animations_enabled()),
            1,
        )
        .replacen(
            "<!--@INITIAL@-->",
            &format!(r#"<script type="application/json" id="initial-data">{data}</script>"#),
            1,
        ),
    )
}

/// SVG markup for a `data:` URL (only the characters that need escaping there).
#[cfg_attr(not(feature = "servo-engine"), allow(dead_code))]
fn svg_data(svg: &str) -> String {
    inline_svg(svg)
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('"', "'")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace(['\n', '\r'], " ")
}

/// Inline the shared theme, icon set and logo into a UI document loaded with
/// `with_html` (the window UI and the menu popup have no URL to fetch them from).
pub fn compose(html: &str) -> String {
    html.replace("/*@THEME@*/", THEME_CSS)
        .replace("//@ICONS@", &icons_js())
        .replace("<!--@LOGO_SMALL@-->", &inline_svg(LOGO_SMALL_SVG))
        .replace("<!--@LOGO@-->", &inline_svg(LOGO_SVG))
}

/// An SVG file as markup to paste into a page: without its metadata block (content
/// credentials, kilobytes per copy), its namespace and its `<title>` (the copies are
/// decorative, and a title would show as a tooltip).
pub fn inline_svg(svg: &str) -> String {
    let mut s = svg.replace(r#" xmlns:c2pa="http://c2pa.org/manifest""#, "");
    for (open, close) in [("<metadata", "</metadata>"), ("<title", "</title>")] {
        while let Some(a) = s.find(open) {
            let Some(b) = s[a..].find(close) else {
                break;
            };
            s.replace_range(a..a + b + close.len(), "");
        }
    }
    s.lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The shared icon script, preceded by a line that switches animations off (`reduce-motion`
/// on `<html>`, see theme.css) when Windows' "Animation effects" setting is off. Every UI
/// document (window UI, popups, ferrix:// pages, error pages) loads this script.
pub fn icons_js() -> String {
    motion_prelude(crate::frame::animations_enabled()) + ICONS_JS
}

fn motion_prelude(animations: bool) -> String {
    format!(
        "if ({}) document.documentElement.classList.add(\"reduce-motion\");\n",
        !animations
    )
}

/// Custom protocol handler for `rb` (`http://ferrix.<page>/<path>` on Windows); `private`: the
/// webview is in a private window.
pub fn handle(request: Request<Vec<u8>>, private: bool) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri();
    let host = uri.host().unwrap_or_default();
    let page = host.strip_prefix("ferrix.").unwrap_or(host);
    if uri.path() == "/_rb/icons.js" {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Cow::Owned(icons_js().into_bytes()))
            .unwrap();
    }
    match asset(page, uri.path()) {
        Some((mime, body)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, format!("{mime}; charset=utf-8"))
            // Internal pages must never be framed by web content.
            .header("X-Frame-Options", "DENY")
            .header(
                "Content-Security-Policy",
                "frame-ancestors 'none'; default-src 'self' 'unsafe-inline'; img-src * data:",
            )
            .header(header::CACHE_CONTROL, "no-store")
            .body(if page == "newtab" && mime == "text/html" {
                Cow::Owned(with_newtab_class(body, private).into_bytes())
            } else {
                Cow::Borrowed(body.as_bytes())
            })
            .unwrap(),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Cow::Borrowed(
                b"<!DOCTYPE html><title>Not found</title><body style='font-family:Segoe UI;padding:40px'><h2>Page not found</h2>" as &[u8],
            ))
            .unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inlined_logos_are_plain_svg() {
        for svg in [LOGO_SVG, LOGO_SMALL_SVG] {
            let s = inline_svg(svg);
            assert!(s.starts_with("<svg") && s.ends_with("</svg>"), "{s}");
            assert!(!s.contains("metadata") && !s.contains("c2pa") && !s.contains("<title"));
            // Plain non-overlapping shapes: no clip paths (a clipped edge showed a light fringe),
            // and no ids, so the shell can inline copies of it side by side.
            assert!(!s.contains("clipPath") && !s.contains("clip-path") && !s.contains(" id="));
            assert!(s.len() < 32 * 1024, "{} bytes", s.len());
        }
        let shell = compose("<div><!--@LOGO_SMALL@--></div>");
        assert!(shell.contains("<svg") && !shell.contains("@LOGO"));
    }

    #[test]
    fn motion_prelude_follows_the_setting() {
        assert!(motion_prelude(false).starts_with("if (true)"));
        assert!(motion_prelude(true).starts_with("if (false)"));
        assert!(compose("<script>//@ICONS@</script>").contains("reduce-motion"));
    }

    #[test]
    fn servo_documents_are_self_contained() {
        for page in [
            "newtab",
            "history",
            "bookmarks",
            "downloads",
            "devices",
            "settings",
            "shortcuts",
            "extensions",
            "engines",
            "licenses",
        ] {
            let html = asset(page, "/").unwrap().1;
            assert!(
                html.contains(ASSET_LINKS) && html.contains(ASSET_SCRIPTS),
                "{page}"
            );
            let doc =
                servo_document(page, r#"[{"req":{"cmd":"x"},"replies":["</script>"]}]"#).unwrap();
            assert!(
                !doc.contains(r#"src="/_rb/"#) && !doc.contains(r#"href="/_rb/"#),
                "{page} still loads a file"
            );
            assert!(
                !doc.contains("@INITIAL@") && !doc.contains("@MOTION@"),
                "{page}"
            );
            assert!(doc.contains(r#"id="initial-data">[{"req""#), "{page}");
            assert!(
                doc.contains("\\u003c/script>"),
                "{page}: data must not end the element"
            );
            // Only the page's own scripts end a script element.
            let ends = doc.matches("</script>").count();
            assert_eq!(ends, html.matches("</script>").count() + 1, "{page}");
        }
        for page in ["newtab", "settings", "history", "shortcuts"] {
            for req in initial_requests(page) {
                assert!(crate::ipc::Msg::parse(req).is_some(), "{req}");
            }
        }
        assert!(servo_document("nope", "[]").is_none());
    }

    #[test]
    fn licenses_page_has_the_gpl_and_the_notices() {
        let html = asset("licenses", "/").unwrap().1;
        assert!(html.contains("GNU GENERAL PUBLIC LICENSE") && html.contains("Version 3, 29 June 2007"));
        assert!(html.contains("THIRD-PARTY SOFTWARE NOTICES AND LICENSES"));
        assert!(html.contains("ABSOLUTELY NO WARRANTY") && html.contains(env!("CARGO_PKG_VERSION")));
        // The texts are escaped: no stray markup from license texts like "<one line to give ...>".
        assert!(!html.contains("<one line to give"));
        assert!(SETTINGS.contains("ABSOLUTELY NO WARRANTY") && SETTINGS.contains("ferrix://licenses"));
    }

    #[test]
    fn sunset_scene_waves_are_numbered() {
        let svg = sunset_svg();
        for n in 1..=3 {
            assert_eq!(
                svg.matches(&format!(r#"class="layer wave w{n}""#)).count(),
                1,
                "{svg}"
            );
        }
        assert_eq!(svg.matches("<img ").count(), 4, "{svg}");
        assert_eq!(
            svg.matches("%3Cpath").count(),
            3,
            "one wave per image: {svg}"
        );
        assert!(svg.contains("viewBox='-80 0 1760 900'"), "{svg}");
        assert_eq!(
            svg.matches("preserveAspectRatio='none'").count(),
            3,
            "waves stretch to the page width: {svg}"
        );
        assert!(newtab_html().contains(r#"<img class="layer" alt="""#));
        set_newtab_look(true, false);
        assert_eq!(newtab_class(false), "sunset still");
        assert_eq!(newtab_class(true), "");
        set_newtab_look(false, true);
        assert_eq!(newtab_class(false), "");
        set_newtab_look(true, true);
        assert_eq!(newtab_class(false), "sunset");
    }

    #[test]
    fn serves_known_pages_and_assets() {
        assert_eq!(asset("newtab", "/").unwrap().0, "text/html");
        assert_eq!(asset("history", "/_rb/common.css").unwrap().0, "text/css");
        assert!(asset("newtab", "/secret").is_none());
        assert!(asset("nope", "/").is_none());
    }

    #[test]
    fn handler_sets_security_headers() {
        let req = Request::builder()
            .uri("http://ferrix.newtab/")
            .body(Vec::new())
            .unwrap();
        let resp = handle(req, false);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["X-Frame-Options"], "DENY");
        let req = Request::builder()
            .uri("http://ferrix.newtab/x")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle(req, false).status(), StatusCode::NOT_FOUND);
    }

    /// Every keyboard shortcut the browser handles is listed on ferrix://shortcuts.
    #[test]
    fn shortcuts_page_lists_every_shortcut() {
        let js = include_str!("../ui/shortcuts.js");
        let start = js.find("const MAP = {").unwrap();
        let end = start + js[start..].find("};").unwrap();
        let display = |combo: &str| -> String {
            combo
                .replace("ArrowLeft", "Left")
                .replace("ArrowRight", "Right")
                .replace("PageDown", "PgDn")
                .replace("PageUp", "PgUp")
                .replace("Ctrl+Shift+=", "Ctrl++")
                .replace("Ctrl+Shift++", "Ctrl++")
                .replace("Ctrl+=", "Ctrl++")
                .replace("Ctrl+Shift+-", "Ctrl+-")
                .replace("BrowserBack", "Mouse button 4")
                .replace("BrowserForward", "Mouse button 5")
        };
        let mut missing = Vec::new();
        for part in js[start..end].split('"').skip(1).step_by(4) {
            let shown = display(part);
            if !SHORTCUTS.contains(&format!("\"{shown}\"")) && !SHORTCUTS.contains(&shown) {
                missing.push(part.to_string());
            }
        }
        assert!(missing.is_empty(), "not on the shortcuts page: {missing:?}");
        // Ctrl+1..9 are generated in a loop.
        assert!(SHORTCUTS.contains("Ctrl+1 ... Ctrl+8") && SHORTCUTS.contains("Ctrl+9"));
    }
}
