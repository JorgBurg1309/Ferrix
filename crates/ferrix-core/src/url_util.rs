// SPDX-License-Identifier: GPL-3.0-or-later
//! Address-bar input handling: deciding whether input is a URL or a search,
//! search engines, and mapping between the user-facing `ferrix://` internal URLs
//! and the real URLs WebView2 uses for custom protocols.

use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, Ipv6Addr};
use url::Url;

/// Scheme name registered as a wry custom protocol for internal pages.
pub const INTERNAL_SCHEME: &str = "ferrix";

/// Internal pages that exist. `ferrix://<name>`.
pub const INTERNAL_PAGES: &[&str] = &[
    "newtab",
    "history",
    "bookmarks",
    "downloads",
    "settings",
    "shortcuts",
    "extensions",
    "engines",
    "devices",
    "licenses",
];

/// Default homepage / new tab page.
pub const NEW_TAB_URL: &str = "ferrix://newtab";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    // "Google" may appear in the UI only as the name of this option (PROMPT.md naming rule
    // exception); no logo or colours, the settings list shows the name only.
    Google,
    Ecosia,
    Bing,
    Brave,
    Startpage,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 6] = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Google,
        SearchEngine::Ecosia,
        SearchEngine::Bing,
        SearchEngine::Brave,
        SearchEngine::Startpage,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Google => "Google",
            SearchEngine::Ecosia => "Ecosia",
            SearchEngine::Bing => "Bing",
            SearchEngine::Brave => "Brave Search",
            SearchEngine::Startpage => "Startpage",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Google => "google",
            SearchEngine::Ecosia => "ecosia",
            SearchEngine::Bing => "bing",
            SearchEngine::Brave => "brave",
            SearchEngine::Startpage => "startpage",
        }
    }

    pub fn from_id(id: &str) -> Option<SearchEngine> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }

    fn base(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=",
            SearchEngine::Google => "https://www.google.com/search?q=",
            SearchEngine::Ecosia => "https://www.ecosia.org/search?q=",
            SearchEngine::Bing => "https://www.bing.com/search?q=",
            SearchEngine::Brave => "https://search.brave.com/search?q=",
            SearchEngine::Startpage => "https://www.startpage.com/do/search?q=",
        }
    }

    /// Where the engine's search suggestions for `query` come from (OpenSearch
    /// suggestions format: `["query", ["suggestion", ...]]`).
    pub fn suggest_url(self, query: &str) -> String {
        let q = encode_query(query);
        match self {
            SearchEngine::DuckDuckGo => format!("https://duckduckgo.com/ac/?q={q}&type=list"),
            // client=firefox answers in the OpenSearch format; oe/ie ask for UTF-8 both ways.
            SearchEngine::Google => format!(
                "https://suggestqueries.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&q={q}"
            ),
            SearchEngine::Ecosia => format!("https://ac.ecosia.org/autocomplete?q={q}&type=list"),
            SearchEngine::Bing => format!("https://www.bing.com/osjson.aspx?query={q}"),
            SearchEngine::Brave => format!("https://search.brave.com/api/suggest?q={q}"),
            SearchEngine::Startpage => format!("https://www.startpage.com/osuggestions?q={q}"),
        }
    }

    /// Full search URL for a query.
    pub fn search_url(self, query: &str) -> String {
        format!("{}{}", self.base(), encode_query(query))
    }
}

/// Percent-encode a query component (form encoding with `+` for spaces).
pub fn encode_query(q: &str) -> String {
    url::form_urlencoded::byte_serialize(q.as_bytes()).collect()
}

const KNOWN_SCHEMES: &[&str] = &[
    "http",
    "https",
    "file",
    "about",
    "data",
    "ftp",
    "mailto",
    "view-source",
    "blob",
    "extension",
];

/// Turn whatever the user typed into the address bar into a URL to load.
/// Returns `None` for empty input.
pub fn resolve_input(input: &str, engine: SearchEngine) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    // A leading '?' forces a search, like Chrome.
    if let Some(rest) = input.strip_prefix('?') {
        let rest = rest.trim();
        return Some(if rest.is_empty() {
            engine.search_url(input)
        } else {
            engine.search_url(rest)
        });
    }
    if let Some(internal) = internal_input(input) {
        return Some(internal);
    }
    if looks_like_windows_path(input)
        && let Ok(u) = Url::from_file_path(input)
    {
        return Some(u.to_string());
    }
    if let Some(scheme) = explicit_scheme(input)
        && KNOWN_SCHEMES.contains(&scheme.as_str())
        && let Ok(u) = Url::parse(input)
    {
        return Some(u.to_string());
    }
    if input.chars().any(char::is_whitespace) {
        return Some(engine.search_url(input));
    }
    if looks_like_host(input) {
        let scheme = if is_local_host(input) {
            "http"
        } else {
            "https"
        };
        if let Ok(u) = Url::parse(&format!("{scheme}://{input}")) {
            return Some(u.to_string());
        }
    }
    Some(engine.search_url(input))
}

/// `ferrix://history` (or `ferrix:history`, or a bare known page like `ferrix://settings/`) → real URL.
fn internal_input(input: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("ferrix://")
        .or_else(|| lower.strip_prefix("ferrix:"))?;
    let (page, tail) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &input[input.len() - (rest.len() - i)..]),
        None => (rest, ""),
    };
    if page.is_empty() {
        return Some(internal_to_real(NEW_TAB_URL));
    }
    Some(internal_to_real(&format!("ferrix://{page}{tail}")))
}

fn explicit_scheme(input: &str) -> Option<String> {
    let idx = input.find(':')?;
    let scheme = &input[..idx];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
        return None;
    }
    Some(scheme.to_ascii_lowercase())
}

fn looks_like_windows_path(input: &str) -> bool {
    let b = input.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || input.starts_with("\\\\")
}

/// Split `host[:port][/path...]` and return the host part.
fn host_part(input: &str) -> &str {
    let end = input.find(['/', '?', '#']).unwrap_or(input.len());
    let authority = &input[..end];
    // strip userinfo
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if authority.starts_with('[') {
        // IPv6 literal
        return match authority.find(']') {
            Some(i) => &authority[..=i],
            None => authority,
        };
    }
    match authority.rfind(':') {
        Some(i) if authority[i + 1..].chars().all(|c| c.is_ascii_digit()) => &authority[..i],
        _ => authority,
    }
}

fn is_local_host(input: &str) -> bool {
    let host = host_part(input).to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<Ipv4Addr>().is_ok()
        || host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .is_some_and(|h| h.parse::<Ipv6Addr>().is_ok())
}

fn looks_like_host(input: &str) -> bool {
    if is_local_host(input) {
        return true;
    }
    let host = host_part(input);
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') && host.len() == 1 {
        return false;
    }
    let host = host.trim_end_matches('.');
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let valid_label = |l: &&str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    if !labels.iter().all(valid_label) {
        return false;
    }
    let tld = labels[labels.len() - 1];
    (tld.len() >= 2 && tld.chars().all(char::is_alphabetic))
        || tld.to_ascii_lowercase().starts_with("xn--")
}

/// Map a user-facing internal URL to the real URL served by the custom protocol.
/// On Windows wry serves custom protocol `rb` at `http://ferrix.<host>/`.
pub fn internal_to_real(url: &str) -> String {
    let Some(rest) = url.strip_prefix("ferrix://") else {
        return url.to_string();
    };
    let (page, tail) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let tail = if tail.starts_with('/') {
        tail.to_string()
    } else {
        format!("/{tail}")
    };
    format!("http://{INTERNAL_SCHEME}.{page}{tail}")
}

/// Map a real URL back to what the address bar should show.
pub fn real_to_display(url: &str) -> String {
    if let Some(page) = internal_page_name(url) {
        let after = url
            .strip_prefix(&format!("http://{INTERNAL_SCHEME}.{page}"))
            .unwrap_or("");
        let after = after.strip_prefix('/').unwrap_or(after);
        return if after.is_empty() {
            format!("ferrix://{page}")
        } else if after.starts_with('?') || after.starts_with('#') {
            format!("ferrix://{page}{after}")
        } else {
            format!("ferrix://{page}/{after}")
        };
    }
    // Extension pages: the engine's scheme carries a vendor name; `extension://` opens the same.
    if let Some(rest) = url.strip_prefix("chrome-extension://") {
        return format!("extension://{rest}");
    }
    url.to_string()
}

/// If `url` is a real internal-page URL (`http://ferrix.history/...`), return the page name.
pub fn internal_page_name(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return None;
    }
    let host = u.host_str()?;
    let page = host.strip_prefix(&format!("{INTERNAL_SCHEME}."))?;
    if INTERNAL_PAGES.contains(&page) {
        Some(page.to_string())
    } else {
        None
    }
}

/// Short site name for a display URL (host without `www.`; internal pages keep
/// `ferrix://name`; other schemes show the URL as it is).
pub fn host_for_display(display: &str) -> String {
    if display.starts_with("ferrix://") {
        return display.trim_end_matches('/').to_string();
    }
    match url::Url::parse(display) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => {
            let h = u.host_str().unwrap_or("");
            let h = h.strip_prefix("www.").unwrap_or(h);
            match u.port() {
                Some(p) => format!("{h}:{p}"),
                None => h.to_string(),
            }
        }
        _ => display.to_string(),
    }
}

/// The https:// address to try instead of an http:// one (HTTPS-only mode). Local and
/// private-network hosts are left alone: they rarely have certificates.
// The `.local`-style checks compare host names (already lowercase), not file extensions.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
pub fn https_upgrade(url: &str) -> Option<String> {
    let mut u = Url::parse(url).ok()?;
    if u.scheme() != "http" {
        return None;
    }
    let host = u.host_str()?.to_ascii_lowercase();
    let private_net = match u.host()? {
        url::Host::Ipv4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
        url::Host::Domain(_) => {
            host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local")
                || host.ends_with(".internal")
                || host.ends_with(".lan")
                || !host.contains('.')
        }
    };
    if private_net {
        return None;
    }
    u.set_scheme("https").ok()?;
    // An explicit port 80 does not carry over to https.
    if u.port() == Some(80) {
        u.set_port(None).ok()?;
    }
    Some(u.to_string())
}

/// The "view-source:" address for a page; None for pages that have no source to show
/// (Ferrix's own pages, view-source pages themselves).
pub fn view_source_url(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    (matches!(u.scheme(), "http" | "https" | "file") && !is_internal(url))
        .then(|| format!("view-source:{url}"))
}

/// True when `title` is the window title the engine gives the developer tools window of a page at
/// `url` ("DevTools - " + the address without "http://" / "https://").
pub fn is_devtools_title_for(title: &str, url: &str) -> bool {
    let Some(rest) = title.strip_prefix("DevTools - ") else {
        return false;
    };
    let bare = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    rest == bare || rest == url
}

/// The site a web address belongs to, for grouping (host without "www."); None for
/// anything but http(s) pages.
pub fn site_key(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") || is_internal(url) {
        return None;
    }
    let host = u.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

pub fn is_internal(url: &str) -> bool {
    internal_page_name(url).is_some()
}

/// Whether a URL should be recorded in history.
pub fn is_recordable(url: &str) -> bool {
    if is_internal(url) {
        return false;
    }
    matches!(
        Url::parse(url).map(|u| u.scheme().to_string()).as_deref(),
        Ok("http" | "https" | "file")
    )
}

/// Origin-relative favicon fallback (`https://host/favicon.ico`).
pub fn default_favicon(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    if u.scheme() != "http" && u.scheme() != "https" || is_internal(url) {
        return None;
    }
    u.host_str()?;
    Some(format!("{}/favicon.ico", u.origin().ascii_serialization()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_source_urls() {
        assert_eq!(
            view_source_url("https://a.test/x?y").as_deref(),
            Some("view-source:https://a.test/x?y")
        );
        assert_eq!(view_source_url("http://ferrix.settings/"), None);
        assert_eq!(view_source_url("view-source:https://a.test/"), None);
        assert_eq!(view_source_url("about:blank"), None);
    }

    #[test]
    fn devtools_titles() {
        assert!(is_devtools_title_for(
            "DevTools - 127.0.0.1:8765/page",
            "http://127.0.0.1:8765/page"
        ));
        assert!(is_devtools_title_for(
            "DevTools - example.com/",
            "https://example.com/"
        ));
        assert!(is_devtools_title_for(
            "DevTools - file:///C:/a.html",
            "file:///C:/a.html"
        ));
        assert!(!is_devtools_title_for(
            "DevTools - example.com/a",
            "https://example.com/"
        ));
        assert!(!is_devtools_title_for(
            "example.com/",
            "https://example.com/"
        ));
    }

    #[test]
    fn site_keys() {
        assert_eq!(
            site_key("https://www.Example.com/a").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            site_key("http://example.com:8080/").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            site_key("https://docs.example.com/").as_deref(),
            Some("docs.example.com")
        );
        assert_eq!(site_key("ferrix://history"), None);
        assert_eq!(site_key("http://ferrix.history/"), None);
        assert_eq!(site_key("file:///C:/x.html"), None);
        assert_eq!(site_key("about:blank"), None);
    }

    #[test]
    fn https_upgrade_skips_local_hosts() {
        assert_eq!(
            https_upgrade("http://example.com/a?b#c").as_deref(),
            Some("https://example.com/a?b#c")
        );
        assert_eq!(
            https_upgrade("http://example.com:80/").as_deref(),
            Some("https://example.com/")
        );
        assert_eq!(
            https_upgrade("http://example.com:8080/").as_deref(),
            Some("https://example.com:8080/")
        );
        assert_eq!(https_upgrade("https://example.com/"), None);
        assert_eq!(https_upgrade("ferrix://settings"), None);
        assert_eq!(https_upgrade("http://localhost:8765/page"), None);
        assert_eq!(https_upgrade("http://127.0.0.1/"), None);
        assert_eq!(https_upgrade("http://192.168.1.1/"), None);
        assert_eq!(https_upgrade("http://10.0.0.2/"), None);
        assert_eq!(https_upgrade("http://[::1]/"), None);
        assert_eq!(https_upgrade("http://router/"), None);
        assert_eq!(https_upgrade("http://printer.local/"), None);
        assert_eq!(
            https_upgrade("http://8.8.8.8/").as_deref(),
            Some("https://8.8.8.8/")
        );
    }

    #[test]
    fn host_for_display_is_short() {
        assert_eq!(
            host_for_display("https://www.example.com/a?b"),
            "example.com"
        );
        assert_eq!(
            host_for_display("http://localhost:8765/page"),
            "localhost:8765"
        );
        assert_eq!(host_for_display("ferrix://settings/"), "ferrix://settings");
        assert_eq!(host_for_display("file:///C:/x.html"), "file:///C:/x.html");
        assert_eq!(host_for_display(""), "");
    }

    fn r(s: &str) -> String {
        resolve_input(s, SearchEngine::DuckDuckGo).unwrap()
    }

    #[test]
    fn empty_input_is_none() {
        assert_eq!(resolve_input("   ", SearchEngine::DuckDuckGo), None);
    }

    #[test]
    fn full_urls_pass_through() {
        assert_eq!(r("https://example.com/a?b=c"), "https://example.com/a?b=c");
        assert_eq!(r("http://example.com"), "http://example.com/");
        assert_eq!(r("about:blank"), "about:blank");
        assert_eq!(r("  https://rust-lang.org  "), "https://rust-lang.org/");
    }

    #[test]
    fn bare_domains_get_https() {
        assert_eq!(r("example.com"), "https://example.com/");
        assert_eq!(
            r("www.rust-lang.org/learn"),
            "https://www.rust-lang.org/learn"
        );
        assert_eq!(
            r("sub.example.co.uk/x?y=1#z"),
            "https://sub.example.co.uk/x?y=1#z"
        );
        assert_eq!(r("example.com:8443/x"), "https://example.com:8443/x");
    }

    #[test]
    fn local_hosts_get_http() {
        assert_eq!(r("localhost"), "http://localhost/");
        assert_eq!(r("localhost:8080/app"), "http://localhost:8080/app");
        assert_eq!(r("127.0.0.1:3000"), "http://127.0.0.1:3000/");
        assert_eq!(r("192.168.1.1"), "http://192.168.1.1/");
        assert_eq!(r("[::1]:8080"), "http://[::1]:8080/");
    }

    #[test]
    fn non_urls_search_duckduckgo() {
        assert_eq!(
            r("rust borrow checker"),
            "https://duckduckgo.com/?q=rust+borrow+checker"
        );
        assert_eq!(r("hello"), "https://duckduckgo.com/?q=hello");
        assert_eq!(
            r("what is 2+2?"),
            "https://duckduckgo.com/?q=what+is+2%2B2%3F"
        );
        assert_eq!(r("c++"), "https://duckduckgo.com/?q=c%2B%2B");
        assert_eq!(r("1.5"), "https://duckduckgo.com/?q=1.5");
        assert_eq!(
            r("example.com is down"),
            "https://duckduckgo.com/?q=example.com+is+down"
        );
    }

    #[test]
    fn question_mark_forces_search() {
        assert_eq!(r("?example.com"), "https://duckduckgo.com/?q=example.com");
    }

    #[test]
    fn unknown_scheme_like_input_is_searched() {
        assert_eq!(r("foo:bar"), "https://duckduckgo.com/?q=foo%3Abar");
        assert_eq!(
            r("javascript:alert(1)"),
            "https://duckduckgo.com/?q=javascript%3Aalert%281%29"
        );
    }

    #[test]
    fn windows_paths_become_file_urls() {
        assert_eq!(r("C:\\Users\\a b\\x.html"), "file:///C:/Users/a%20b/x.html");
    }

    #[test]
    fn other_engines() {
        assert_eq!(
            resolve_input("a b", SearchEngine::Ecosia).unwrap(),
            "https://www.ecosia.org/search?q=a+b"
        );
        assert_eq!(
            resolve_input("a", SearchEngine::Bing).unwrap(),
            "https://www.bing.com/search?q=a"
        );
        for e in SearchEngine::ALL {
            assert_eq!(SearchEngine::from_id(e.id()), Some(e));
            assert!(e.search_url("x").starts_with("https://"));
        }
        assert_eq!(SearchEngine::from_id("nope"), None);
    }

    #[test]
    fn google_urls() {
        let g = SearchEngine::Google;
        assert_eq!(
            g.search_url("rust borrow checker"),
            "https://www.google.com/search?q=rust+borrow+checker"
        );
        assert_eq!(
            g.search_url("a&b=c/d?é #1"),
            "https://www.google.com/search?q=a%26b%3Dc%2Fd%3F%C3%A9+%231"
        );
        assert_eq!(
            resolve_input("hello world", g).unwrap(),
            "https://www.google.com/search?q=hello+world"
        );
        assert_eq!(
            resolve_input("?example.com", g).unwrap(),
            "https://www.google.com/search?q=example.com"
        );
        // Addresses are still opened, not searched.
        assert_eq!(
            resolve_input("example.com", g).unwrap(),
            "https://example.com/"
        );
        assert_eq!(
            g.suggest_url("te st"),
            "https://suggestqueries.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&q=te+st"
        );
        assert_eq!(SearchEngine::from_id("google"), Some(g));
        assert_eq!(g.name(), "Google");
        assert_eq!(SearchEngine::default(), SearchEngine::DuckDuckGo);
    }

    #[test]
    fn internal_urls_round_trip() {
        assert_eq!(r("ferrix://history"), "http://ferrix.history/");
        assert_eq!(r("ferrix://settings/"), "http://ferrix.settings/");
        assert_eq!(r("FERRIX://Downloads"), "http://ferrix.downloads/");
        assert_eq!(r("ferrix:bookmarks"), "http://ferrix.bookmarks/");
        assert_eq!(
            r("ferrix://history?q=Rust"),
            "http://ferrix.history/?q=Rust"
        );
        assert_eq!(r("ferrix://"), "http://ferrix.newtab/");
        assert_eq!(
            real_to_display("http://ferrix.history/"),
            "ferrix://history"
        );
        assert_eq!(
            real_to_display("http://ferrix.history/?q=x"),
            "ferrix://history?q=x"
        );
        assert_eq!(real_to_display("http://ferrix.history"), "ferrix://history");
        assert_eq!(
            real_to_display("chrome-extension://abc/options.html"),
            "extension://abc/options.html"
        );
        assert_eq!(
            real_to_display("https://example.com/"),
            "https://example.com/"
        );
        assert_eq!(internal_to_real("ferrix://newtab"), "http://ferrix.newtab/");
        assert_eq!(internal_to_real("https://x.y/"), "https://x.y/");
    }

    #[test]
    fn internal_detection() {
        assert!(is_internal("http://ferrix.history/"));
        assert!(!is_internal("http://ferrix.evil.com/"));
        assert!(!is_internal("https://example.com/"));
        assert_eq!(
            internal_page_name("http://ferrix.settings/x").as_deref(),
            Some("settings")
        );
    }

    #[test]
    fn recordable_urls() {
        assert!(is_recordable("https://example.com/"));
        assert!(is_recordable("file:///C:/x.html"));
        assert!(!is_recordable("about:blank"));
        assert!(!is_recordable("http://ferrix.history/"));
        assert!(!is_recordable("data:text/html,hi"));
    }

    #[test]
    fn favicon_fallback() {
        assert_eq!(
            default_favicon("https://example.com/a/b").as_deref(),
            Some("https://example.com/favicon.ico")
        );
        assert_eq!(
            default_favicon("http://localhost:8080/a").as_deref(),
            Some("http://localhost:8080/favicon.ico")
        );
        assert_eq!(default_favicon("about:blank"), None);
        assert_eq!(default_favicon("http://ferrix.history/"), None);
    }
}
