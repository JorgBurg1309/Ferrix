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
const HISTORY: &str = include_str!("../ui/pages/history.html");
const BOOKMARKS: &str = include_str!("../ui/pages/bookmarks.html");
const DOWNLOADS: &str = include_str!("../ui/pages/downloads.html");
const SETTINGS: &str = include_str!("../ui/pages/settings.html");
const SHORTCUTS: &str = include_str!("../ui/pages/shortcuts.html");
const EXTENSIONS: &str = include_str!("../ui/pages/extensions.html");
const ENGINES: &str = include_str!("../ui/pages/engines.html");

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
        "newtab" => NEWTAB,
        "history" => HISTORY,
        "bookmarks" => BOOKMARKS,
        "downloads" => DOWNLOADS,
        "settings" => SETTINGS,
        "shortcuts" => SHORTCUTS,
        "extensions" => EXTENSIONS,
        "engines" => ENGINES,
        _ => return None,
    };
    Some(("text/html", html))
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

/// Custom protocol handler for `rb` (`http://ferrix.<page>/<path>` on Windows).
pub fn handle(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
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
            .body(Cow::Borrowed(body.as_bytes()))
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
        let resp = handle(req);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["X-Frame-Options"], "DENY");
        let req = Request::builder()
            .uri("http://ferrix.newtab/x")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle(req).status(), StatusCode::NOT_FOUND);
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
