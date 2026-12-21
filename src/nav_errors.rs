// SPDX-License-Identifier: GPL-3.0-or-later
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
    /// HTTPS-only mode: the site has no working https version.
    HttpsOnly,
    /// The experimental engine (Servo) stopped while showing the page.
    Engine,
    /// Something else went wrong.
    Other,
}

/// Ferrix's own status for a failure WebView2 reported as UNKNOWN (0) that turned out
/// not to be a download or a stopped load.
pub const UNKNOWN_CONFIRMED: i32 = 1000;

/// Statuses WebView2 also reports when a load turns into a download or is stopped
/// (UNKNOWN, CONNECTION_ABORTED): only an error if no download/stop follows.
pub fn needs_recheck(status: i32) -> bool {
    matches!(status, 0 | 9)
}

/// Ferrix's own status for "HTTPS-only mode could not upgrade this page" (WebView2's
/// statuses are small numbers).
pub const HTTPS_ONLY_STATUS: i32 = 1001;
/// Our status for "the experimental engine (Servo) stopped while showing this page".
pub const ENGINE_FAILED_STATUS: i32 = 1002;

/// Map `COREWEBVIEW2_WEB_ERROR_STATUS` to a kind. `None` for statuses that are not
/// errors worth a page (navigation cancelled, e.g. by a new navigation or a download).
pub fn classify(status: i32) -> Option<ErrorKind> {
    Some(match status {
        1..=5 => ErrorKind::Certificate,
        13 => ErrorKind::NotFound,
        6 | 7 | 9..=12 => ErrorKind::Connection,
        HTTPS_ONLY_STATUS => ErrorKind::HttpsOnly,
        ENGINE_FAILED_STATUS => ErrorKind::Engine,
        // OPERATION_CANCELED, and UNKNOWN (also reported for aborted loads).
        0 | 14 => return None,
        _ => ErrorKind::Other,
    })
}

/// The WebView2 status matching the reason text of Servo's own error page (Servo has no
/// status codes), so Servo tabs get the same Ferrix error page.
#[cfg_attr(not(feature = "servo-engine"), allow(dead_code))]
pub fn servo_error_status(reason: &str) -> i32 {
    let r = reason.to_ascii_lowercase();
    if r.contains("dns")
        || r.contains("lookup")
        || r.contains("no such host")
        || r.contains("resolve")
    {
        13
    } else if r.contains("refused") {
        12
    } else if r.contains("timed out") || r.contains("timeout") {
        7
    } else if r.contains("reset") {
        10
    } else if r.contains("connection") || r.contains("connect") {
        6
    } else {
        UNKNOWN_CONFIRMED
    }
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
        HTTPS_ONLY_STATUS => "HTTPS_ONLY_UNAVAILABLE",
        ENGINE_FAILED_STATUS => "SERVO_STOPPED",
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
        ENGINE_FAILED_STATUS => (
            "Servo couldn't show this page".to_string(),
            format!(
                "The experimental Servo engine stopped while showing {host}. WebView2, the standard engine, can show it."
            ),
        ),
        HTTPS_ONLY_STATUS => (
            "This site has no secure version".to_string(),
            format!(
                "Ferrix is set to use only secure (HTTPS) connections, but {host} does not offer one. If you continue, others on the network can see and change what you send and receive."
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
        Some(ErrorKind::HttpsOnly) => "https",
        Some(ErrorKind::Engine) => "engine",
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
    // Only the latest navigation's failure counts: a superseded one (reload cut short by
    // a new navigation, ...) must not replace the page the user went to since.
    let latest = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let started = latest.clone();
    let on_start =
        webview2_com::NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut id = 0u64;
                unsafe { args.NavigationId(&raw mut id)? };
                started.set(id);
            }
            Ok(())
        }));
    unsafe { core.add_NavigationStarting(&on_start, &raw mut token)? };
    let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
        let (Some(sender), Some(args)) = (sender, args) else {
            return Ok(());
        };
        unsafe {
            let mut ok = BOOL(1);
            args.IsSuccess(&raw mut ok)?;
            if ok.as_bool() {
                return Ok(());
            }
            let mut id = 0u64;
            args.NavigationId(&raw mut id)?;
            if id != latest.get() {
                return Ok(());
            }
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            args.WebErrorStatus(&raw mut status)?;
            // UNKNOWN (0) is checked again by the app: it is also what downloads and
            // stopped loads report.
            if status.0 != 0 && classify(status.0).is_none() {
                return Ok(());
            }
            let mut src = PWSTR::null();
            sender.Source(&raw mut src)?;
            let url = take_pwstr(src);
            let _ = proxy.send_event(UserEvent::NavError {
                tab,
                url,
                status: status.0,
                checked: !needs_recheck(status.0),
            });
        }
        Ok(())
    }));
    unsafe { core.add_NavigationCompleted(&handler, &raw mut token) }
}

/// The user's certificate decisions this session, by (private profile, host).
#[derive(Debug, Default)]
pub struct SiteDecisions {
    /// Visit despite the certificate error.
    allowed: std::collections::HashSet<(bool, String)>,
    /// Hosts the user chose to visit over plain http although HTTPS-only mode is on.
    http_allowed: std::collections::HashSet<(bool, String)>,
    /// HTTPS-only mode, for normal and private windows (`[normal, private]`).
    pub https_only: [bool; 2],
    /// Stopped allowing: show the warning again (with this error status). WebView2 keeps
    /// its own "allow" for the session, so these navigations are stopped by Ferrix.
    revoked: std::collections::HashMap<(bool, String), i32>,
}

impl SiteDecisions {
    pub fn allow(&mut self, private: bool, host: &str) {
        self.revoked.remove(&(private, host.to_string()));
        self.allowed.insert((private, host.to_string()));
    }

    pub fn revoke(&mut self, private: bool, host: &str, status: i32) {
        self.allowed.remove(&(private, host.to_string()));
        self.revoked.insert((private, host.to_string()), status);
    }

    pub fn allows(&self, private: bool, host: &str) -> bool {
        self.allowed.contains(&(private, host.to_string()))
    }

    pub fn allow_http(&mut self, private: bool, host: &str) {
        self.http_allowed.insert((private, host.to_string()));
    }

    /// HTTPS-only mode: the https address to load instead of `url`, if any.
    pub fn upgrade(&self, private: bool, url: &str) -> Option<String> {
        if !self.https_only[usize::from(private)] {
            return None;
        }
        let up = crate::url_util::https_upgrade(url)?;
        let host = url::Url::parse(url).ok()?.host_str()?.to_string();
        (!self.http_allowed.contains(&(private, host))).then_some(up)
    }

    /// The error status to show instead of loading a page from `host`, if revoked.
    pub fn blocked(&self, private: bool, host: &str) -> Option<i32> {
        self.revoked.get(&(private, host.to_string())).copied()
    }
}

pub type SharedDecisions = std::sync::Arc<std::sync::Mutex<SiteDecisions>>;

/// Let pages through whose certificate the user accepted (see `SharedDecisions`); other
/// certificate errors keep failing and get Ferrix's warning page.
pub fn attach_cert(
    webview: &wry::WebView,
    private: bool,
    allowed: SharedDecisions,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW, ICoreWebView2_14,
    };
    use webview2_com::ServerCertificateErrorDetectedEventHandler;
    use windows::core::Interface;
    let w14: ICoreWebView2_14 = webview.webview().cast()?;
    let mut token = 0i64;
    let handler = ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        unsafe {
            let mut uri = PWSTR::null();
            args.RequestUri(&raw mut uri)?;
            let uri = take_pwstr(uri);
            let host = url::Url::parse(&uri)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string));
            let ok = host.is_some_and(|h| allowed.lock().is_ok_and(|a| a.allows(private, &h)));
            if ok {
                args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW)?;
            }
        }
        Ok(())
    }));
    unsafe { w14.add_ServerCertificateErrorDetected(&handler, &raw mut token) }
}

/// What the address bar says about a page's connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// Empty address bar (new tab page).
    None,
    /// A ferrix:// page.
    Internal,
    /// https with a valid certificate.
    Secure,
    /// Plain http.
    Insecure,
    /// The page failed with a certificate error (warning page shown).
    CertError,
    /// https whose invalid certificate the user accepted.
    CertBypassed,
    /// file:, data:, ... (no connection to judge).
    Local,
}

impl Security {
    pub fn id(self) -> &'static str {
        match self {
            Security::None => "none",
            Security::Internal => "internal",
            Security::Secure => "secure",
            Security::Insecure => "insecure",
            Security::CertError => "cert-error",
            Security::CertBypassed => "cert-bypassed",
            Security::Local => "local",
        }
    }
}

/// Security state for a display URL. `error`: the tab shows an error page (`Some(true)`
/// for the certificate warning); `bypassed`: the user accepted this host's invalid
/// certificate.
pub fn security(display_url: &str, error: Option<bool>, bypassed: bool) -> Security {
    if display_url.is_empty() {
        Security::None
    } else if display_url.starts_with("ferrix://") {
        Security::Internal
    } else if error == Some(true) {
        Security::CertError
    } else if error.is_some() {
        // Nothing was loaded from the site.
        Security::Local
    } else if display_url.starts_with("https://") {
        if bypassed {
            Security::CertBypassed
        } else {
            Security::Secure
        }
    } else if display_url.starts_with("http://") {
        Security::Insecure
    } else {
        Security::Local
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cert_decisions() {
        let mut d = super::SiteDecisions::default();
        assert!(!d.allows(false, "a.test"));
        d.allow(false, "a.test");
        assert!(d.allows(false, "a.test"));
        assert!(
            !d.allows(true, "a.test"),
            "private windows decide separately"
        );
        assert_eq!(d.blocked(false, "a.test"), None);
        d.revoke(false, "a.test", 2);
        assert!(!d.allows(false, "a.test"));
        assert_eq!(d.blocked(false, "a.test"), Some(2));
        d.allow(false, "a.test");
        assert_eq!(d.blocked(false, "a.test"), None);
    }

    #[test]
    fn https_only_decisions() {
        let mut d = super::SiteDecisions::default();
        assert_eq!(d.upgrade(false, "http://a.test/x"), None, "off by default");
        d.https_only = [true, false];
        assert_eq!(
            d.upgrade(false, "http://a.test/x").as_deref(),
            Some("https://a.test/x")
        );
        assert_eq!(d.upgrade(true, "http://a.test/x"), None);
        assert_eq!(d.upgrade(false, "http://localhost/"), None);
        d.allow_http(false, "a.test");
        assert_eq!(d.upgrade(false, "http://a.test/x"), None);
        assert!(d.upgrade(false, "http://b.test/").is_some());
        assert_eq!(
            super::classify(super::HTTPS_ONLY_STATUS),
            Some(super::ErrorKind::HttpsOnly)
        );
        assert!(super::needs_recheck(0) && super::needs_recheck(9));
        assert!(!super::needs_recheck(13) && !super::needs_recheck(super::HTTPS_ONLY_STATUS));
    }

    #[test]
    fn security_states() {
        use super::Security as S;
        use super::security;
        assert_eq!(security("", None, false), S::None);
        assert_eq!(security("ferrix://settings", None, false), S::Internal);
        assert_eq!(security("https://a.test/", None, false), S::Secure);
        assert_eq!(security("https://a.test/", None, true), S::CertBypassed);
        assert_eq!(security("https://a.test/", Some(true), false), S::CertError);
        assert_eq!(security("https://a.test/", Some(true), true), S::CertError);
        assert_eq!(security("https://a.test/", Some(false), false), S::Local);
        assert_eq!(security("http://a.test/", None, false), S::Insecure);
        assert_eq!(security("file:///C:/a.html", None, false), S::Local);
        assert_eq!(
            security("ferrix://settings", Some(true), false),
            S::Internal
        );
        assert_eq!(S::CertBypassed.id(), "cert-bypassed");
    }

    use super::*;

    #[test]
    fn classifies_statuses() {
        assert_eq!(classify(2), Some(ErrorKind::Certificate));
        assert_eq!(classify(13), Some(ErrorKind::NotFound));
        assert_eq!(classify(12), Some(ErrorKind::Connection));
        assert_eq!(classify(14), None);
        assert_eq!(classify(0), None);
        assert_eq!(classify(16), Some(ErrorKind::Other));
        assert_eq!(classify(ENGINE_FAILED_STATUS), Some(ErrorKind::Engine));
    }

    #[test]
    fn engine_error_page_offers_both_engines() {
        let html = render("https://a.example/", ENGINE_FAILED_STATUS, "light", |q| {
            q.to_string()
        });
        assert!(html.contains("SERVO_STOPPED"));
        assert!(html.contains("Servo couldn"));
        assert!(html.contains("engine"));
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
