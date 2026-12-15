//! Ferrix's own error pages for failed navigations (instead of the engine's built-in
//! ones): connection problems and certificate errors.
//!
//! `NavigationCompleted` on the underlying `ICoreWebView2` reports the failure; the app
//! then replaces the page with a document rendered from `ui/pages/error.html`.

use crate::app::UserEvent;
use crate::window::TabId;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS;
use webview2_com::{NavigationCompletedEventHandler, take_pwstr};
use windows::core::{BOOL, PWSTR};
use wry::WebViewExtWindows;

const TEMPLATE: &str = include_str!("../ui/pages/error.html");

/// What kind of failure a WebView2 error status is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The site's certificate is not valid (expired, wrong name, revoked, untrusted).
    Certificate,
    /// The host name could not be resolved.
    NotFound,
    /// Connection refused/reset/timed out/offline.
    Connection,
    /// Something else went wrong.
    Other,
}

/// Map `COREWEBVIEW2_WEB_ERROR_STATUS` to a kind. `None` for statuses that are not
/// errors worth a page (navigation cancelled, e.g. by a new navigation or a download).
pub fn classify(status: i32) -> Option<ErrorKind> {
    Some(match status {
        1..=5 => ErrorKind::Certificate,
        13 => ErrorKind::NotFound,
        6 | 7 | 9..=12 => ErrorKind::Connection,
        14 => return None, // OPERATION_CANCELED
        0 => return None,  // UNKNOWN: also reported for aborted loads
        _ => ErrorKind::Other,
    })
}

/// (title, explanation, technical code) for an error status.
pub fn describe(status: i32, host: &str) -> (String, String, &'static str) {
    let code = match status {
        1 => "CERT_COMMON_NAME_INVALID",
        2 => "CERT_DATE_INVALID",
        3 => "CLIENT_CERT_ERROR",
        4 => "CERT_REVOKED",
        5 => "CERT_INVALID",
        6 => "SERVER_UNREACHABLE",
        7 => "TIMED_OUT",
        8 => "INVALID_RESPONSE",
        9 => "CONNECTION_ABORTED",
        10 => "CONNECTION_RESET",
        11 => "INTERNET_DISCONNECTED",
        12 => "CONNECTION_REFUSED",
        13 => "NAME_NOT_RESOLVED",
        15 => "REDIRECT_FAILED",
        17 | 18 => "AUTH_REQUIRED",
        _ => "UNEXPECTED_ERROR",
    };
    let (title, text) = match status {
        1 => (
            "Your connection is not private".to_string(),
            format!(
                "The certificate presented by {host} was issued for a different site. Someone may be trying to impersonate it, or the server is misconfigured."
            ),
        ),
        2 => (
            "Your connection is not private".to_string(),
            format!(
                "The certificate of {host} has expired or is not valid yet. Check your computer's clock; otherwise the site may be misconfigured or someone may be intercepting the connection."
            ),
        ),
        3..=5 => (
            "Your connection is not private".to_string(),
            format!(
                "The certificate of {host} is not trusted. Attackers might be trying to steal your information (for example passwords or credit cards)."
            ),
        ),
        13 => (
            "Can't find this site".to_string(),
            format!(
                "The address {host} could not be found. Check it for typos, or search for it instead."
            ),
        ),
        11 => (
            "You're offline".to_string(),
            "Ferrix can't reach the internet. Check your network connection and try again."
                .to_string(),
        ),
        7 => (
            "This site took too long to respond".to_string(),
            format!("{host} did not answer in time. It may be busy or down."),
        ),
        6 | 9 | 10 | 12 => (
            "Can't reach this site".to_string(),
            format!(
                "{host} refused or dropped the connection. It may be down, or a firewall may be blocking it."
            ),
        ),
        _ => (
            "Something went wrong".to_string(),
            format!("Ferrix couldn't load the page from {host}."),
        ),
    };
    (title, text, code)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The error page document for a failed `url`. `theme`: "light", "dark" or "private".
/// `search` makes the search URL for a query (the user's search engine).
pub fn render(url: &str, status: i32, theme: &str, search: impl Fn(&str) -> String) -> String {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| url.to_string());
    let (title, text, code) = describe(status, &host);
    let kind = match classify(status) {
        Some(ErrorKind::Certificate) => "cert",
        Some(ErrorKind::NotFound) => "notfound",
        _ => "net",
    };
    crate::internal_pages::compose(TEMPLATE)
        .replace("{{THEME}}", theme)
        .replace("{{KIND}}", kind)
        .replace("{{TITLE}}", &html_escape(&title))
        .replace("{{TEXT}}", &html_escape(&text))
        .replace("{{CODE}}", code)
        .replace("{{HOST}}", &html_escape(&host))
        // JSON string literal for the script (safe inside <script>: no "</" possible
        // after escaping '<').
        .replace(
            "{{URL_JSON}}",
            &serde_json::to_string(url)
                .unwrap_or_default()
                .replace('<', "\\u003c"),
        )
        .replace(
            "{{SEARCH_JSON}}",
            &serde_json::to_string(&search(&host))
                .unwrap_or_default()
                .replace('<', "\\u003c"),
        )
        .replace("{{URL}}", &html_escape(url))
}

/// Report failed navigations of a content webview as `UserEvent::NavError`.
pub fn attach(
    webview: &wry::WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    let core = webview.webview();
    let mut token = 0i64;
    let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
        let (Some(sender), Some(args)) = (sender, args) else {
            return Ok(());
        };
        unsafe {
            let mut ok = BOOL(1);
            args.IsSuccess(&mut ok)?;
            if ok.as_bool() {
                return Ok(());
            }
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            args.WebErrorStatus(&mut status)?;
            if classify(status.0).is_none() {
                return Ok(());
            }
            let mut src = PWSTR::null();
            sender.Source(&mut src)?;
            let url = take_pwstr(src);
            let _ = proxy.send_event(UserEvent::NavError {
                tab,
                url,
                status: status.0,
            });
        }
        Ok(())
    }));
    unsafe { core.add_NavigationCompleted(&handler, &mut token) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_statuses() {
        assert_eq!(classify(2), Some(ErrorKind::Certificate));
        assert_eq!(classify(13), Some(ErrorKind::NotFound));
        assert_eq!(classify(12), Some(ErrorKind::Connection));
        assert_eq!(classify(14), None);
        assert_eq!(classify(0), None);
        assert_eq!(classify(16), Some(ErrorKind::Other));
    }

    #[test]
    fn renders_escaped_page() {
        let html = render("https://bad.example/<script>", 13, "dark", |q| {
            format!("https://s/?q={q}")
        });
        assert!(html.contains("Can't find this site") || html.contains("Can&#39;t find this site"));
        assert!(html.contains("bad.example"));
        assert!(!html.contains("<script>\""));
        assert!(!html.contains("{{"));
        assert!(html.contains("NAME_NOT_RESOLVED"));
        assert!(html.contains("\"https://s/?q=bad.example\""));
        let cert = render("https://expired.example/", 2, "light", |q| q.into());
        assert!(cert.contains("not private"));
        assert!(cert.contains("data-kind=\"cert\""));
    }
}
