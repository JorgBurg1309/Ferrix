//! Serves the built-in `rb://` pages (embedded in the binary) through a wry
//! custom protocol. Pages fetch their data over IPC, so this handler is a
//! pure static-asset server and needs no access to browser state.

use std::borrow::Cow;
use wry::http::{Request, Response, StatusCode, header};

const COMMON_CSS: &str = include_str!("../ui/pages/common.css");
const COMMON_JS: &str = include_str!("../ui/pages/common.js");
const NEWTAB: &str = include_str!("../ui/pages/newtab.html");
const HISTORY: &str = include_str!("../ui/pages/history.html");
const BOOKMARKS: &str = include_str!("../ui/pages/bookmarks.html");
const DOWNLOADS: &str = include_str!("../ui/pages/downloads.html");
const SETTINGS: &str = include_str!("../ui/pages/settings.html");
const SHORTCUTS: &str = include_str!("../ui/pages/shortcuts.html");

/// Look up an asset by (page host, path). Returns (mime, body).
pub fn asset(page: &str, path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/_rb/common.css" => return Some(("text/css", COMMON_CSS)),
        "/_rb/common.js" => return Some(("text/javascript", COMMON_JS)),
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
        _ => return None,
    };
    Some(("text/html", html))
}

/// Custom protocol handler for `rb` (`http://rb.<page>/<path>` on Windows).
pub fn handle(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri();
    let host = uri.host().unwrap_or_default();
    let page = host.strip_prefix("rb.").unwrap_or(host);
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
    fn serves_known_pages_and_assets() {
        assert_eq!(asset("newtab", "/").unwrap().0, "text/html");
        assert_eq!(asset("history", "/_rb/common.css").unwrap().0, "text/css");
        assert!(asset("newtab", "/secret").is_none());
        assert!(asset("nope", "/").is_none());
    }

    #[test]
    fn handler_sets_security_headers() {
        let req = Request::builder()
            .uri("http://rb.newtab/")
            .body(Vec::new())
            .unwrap();
        let resp = handle(req);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["X-Frame-Options"], "DENY");
        let req = Request::builder()
            .uri("http://rb.newtab/x")
            .body(Vec::new())
            .unwrap();
        assert_eq!(handle(req).status(), StatusCode::NOT_FOUND);
    }
}
