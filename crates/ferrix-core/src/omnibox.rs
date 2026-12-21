// SPDX-License-Identifier: GPL-3.0-or-later
//! Address bar suggestions: matches from history and bookmarks while typing, and the
//! inline completion of a typed site name (`exa` → `example.com/`).
//!
//! The first suggestion is always what Enter does: open the inline completion when
//! there is one, else open the typed address or search for the typed words. Below it
//! come the best matches from history and bookmarks.

use crate::url_util::{self, SearchEngine};

/// What a suggestion row is (decides its icon in the dropdown).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Search the engine for the typed text.
    Search,
    /// Open the typed address.
    Url,
    History,
    Bookmark,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Search => "search",
            Kind::Url => "url",
            Kind::History => "history",
            Kind::Bookmark => "bookmark",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub kind: Kind,
    /// Main line: the page title, or the search words.
    pub title: String,
    /// Address shown under / next to the title (display form, `ferrix://` for internal pages).
    pub url: String,
    /// Where the suggestion goes (real URL).
    pub target: String,
    pub favicon: Option<String>,
}

/// One page the user knows (history entry or bookmark).
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub visits: u32,
    pub bookmarked: bool,
    pub favicon: Option<&'a str>,
}

/// Maximum number of rows in the dropdown.
pub const MAX_ROWS: usize = 8;
/// History/bookmark rows shown above the search engine's suggestions.
const LOCAL_FIRST: usize = 3;
/// Search engine suggestions shown at most.
pub const MAX_REMOTE: usize = 4;

/// Parse an OpenSearch suggestions response (`["query", ["a", "b", ...], ...]`):
/// up to `MAX_REMOTE` phrases, without the query itself and duplicates.
pub fn parse_remote(body: &[u8], query: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let q = query.trim().to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for p in v
        .get(1)
        .and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str())
    {
        let p = p.trim();
        if p.is_empty() || p.to_lowercase() == q || out.iter().any(|o| o.eq_ignore_ascii_case(p)) {
            continue;
        }
        out.push(p.to_string());
        if out.len() == MAX_REMOTE {
            break;
        }
    }
    out
}

/// Whether to ask the search engine for suggestions for this input: not for addresses
/// (they would leak the sites the user visits) and not for very short or long input.
pub fn wants_remote(typed: &str) -> bool {
    let t = typed.trim();
    let n = t.chars().count();
    if !(2..=120).contains(&n) || t.contains("://") || t.starts_with("ferrix:") {
        return false;
    }
    // A single word with a dot or slash looks like an address ("example.com/a").
    t.contains(char::is_whitespace) || t.starts_with('?') || !t.contains(['.', '/', ':'])
}

/// The address without scheme and `www.`, as typed by people (`example.com/a`).
pub fn strip_url(url: &str) -> &str {
    let s = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    s.strip_prefix("www.").unwrap_or(s)
}

/// The inline completion for `typed`: the stripped address of the most visited known
/// page that starts with what was typed (shorter addresses win ties). Only for input
/// that looks like the start of an address (no spaces, not a search with `?`).
pub fn inline_completion(typed: &str, known: &[Known]) -> Option<(String, String)> {
    let t = typed.to_lowercase();
    if t.is_empty() || t.contains(char::is_whitespace) || t.starts_with('?') {
        return None;
    }
    // People type "www.ex" or "https://ex" too.
    let t = strip_url(&t);
    if t.is_empty() {
        return None;
    }
    let web = known
        .iter()
        .filter(|k| k.url.starts_with("http://") || k.url.starts_with("https://"))
        .map(|k| {
            let s = strip_url(k.url);
            (
                k,
                s.strip_suffix('/')
                    .filter(|r| !r.contains('/'))
                    .unwrap_or(s),
            )
        });
    // The typed text already is a known page: nothing to complete.
    if web.clone().any(|(_, s)| s.eq_ignore_ascii_case(t)) {
        return None;
    }
    web.filter(|(_, s)| s.len() > t.len() && s.to_lowercase().starts_with(t))
        .max_by(|(a, sa), (b, sb)| {
            let score = |k: &Known| k.visits + if k.bookmarked { 5 } else { 0 };
            score(a)
                .cmp(&score(b))
                .then_with(|| sb.len().cmp(&sa.len()))
        })
        .map(|(k, s)| {
            // Keep what the user typed (case, "www.") and append the rest.
            let rest = &s[t.len()..];
            (format!("{typed}{rest}"), k.url.to_string())
        })
}

fn match_score(query: &str, k: &Known) -> Option<u32> {
    let display = url_util::real_to_display(k.url);
    let text = crate::tab_search::score(query, k.title, strip_url(&display))?;
    let q = query.trim().to_lowercase();
    let host_prefix = strip_url(&display).to_lowercase().starts_with(&q);
    Some(
        text * 4
            + if host_prefix { 60 } else { 0 }
            + k.visits.min(20) * 2
            + if k.bookmarked { 12 } else { 0 },
    )
}

/// Suggestions for the text in the address bar.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Suggestions {
    pub rows: Vec<Suggestion>,
    /// The typed text completed inline (row 0 is its page), if any.
    pub inline: Option<String>,
}

/// Suggestions for the text in the address bar. `complete`: allow the inline completion
/// (off while the user deletes text, so Enter opens exactly what is left).
/// `remote`: the search engine's suggestions for this text (may be empty).
pub fn suggest(
    typed: &str,
    known: &[Known],
    remote: &[String],
    engine: SearchEngine,
    complete: bool,
) -> Suggestions {
    let input = typed.trim();
    if input.is_empty() {
        return Suggestions::default();
    }
    let mut out = Vec::new();
    let inline = complete.then(|| inline_completion(input, known)).flatten();
    match &inline {
        Some((_, target)) => {
            let k = known.iter().find(|k| k.url == target);
            out.push(Suggestion {
                kind: if k.is_some_and(|k| k.bookmarked) {
                    Kind::Bookmark
                } else {
                    Kind::History
                },
                title: k.map_or_default(|k| k.title.to_string()),
                url: url_util::real_to_display(target),
                target: target.clone(),
                favicon: k.and_then(|k| k.favicon).map(str::to_string),
            });
        }
        None => {
            if let Some(target) = url_util::resolve_input(input, engine) {
                let search = engine.search_url(input.strip_prefix('?').unwrap_or(input).trim());
                if target == search {
                    out.push(Suggestion {
                        kind: Kind::Search,
                        title: input.strip_prefix('?').unwrap_or(input).trim().to_string(),
                        url: format!("{} search", engine.name()),
                        target,
                        favicon: None,
                    });
                } else {
                    out.push(Suggestion {
                        kind: Kind::Url,
                        title: String::new(),
                        url: url_util::real_to_display(&target),
                        target,
                        favicon: None,
                    });
                }
            }
        }
    }
    let query = input.strip_prefix('?').unwrap_or(input);
    let mut ranked: Vec<(u32, usize)> = known
        .iter()
        .enumerate()
        .filter_map(|(i, k)| match_score(query, k).map(|s| (s, i)))
        .collect();
    // Stable sort: equal scores keep the given order (most recent first).
    ranked.sort_by_key(|&(s, _)| std::cmp::Reverse(s));
    let mut local = Vec::new();
    for (_, i) in ranked {
        if local.len() >= MAX_ROWS {
            break;
        }
        let k = &known[i];
        if out
            .iter()
            .chain(&local)
            .any(|s: &Suggestion| same_page(&s.target, k.url))
        {
            continue;
        }
        local.push(Suggestion {
            kind: if k.bookmarked {
                Kind::Bookmark
            } else {
                Kind::History
            },
            title: k.title.to_string(),
            url: url_util::real_to_display(k.url),
            target: k.url.to_string(),
            favicon: k.favicon.map(str::to_string),
        });
    }
    // A few pages first, then the engine's suggestions, then more pages.
    let remote: Vec<Suggestion> = remote
        .iter()
        .take(MAX_REMOTE)
        .map(|p| Suggestion {
            kind: Kind::Search,
            title: p.clone(),
            url: String::new(),
            target: engine.search_url(p),
            favicon: None,
        })
        .filter(|r| !out.iter().any(|o| o.target == r.target))
        .collect();
    let split = local.len().min(LOCAL_FIRST);
    let rest = local.split_off(split);
    out.extend(local);
    out.extend(remote);
    out.extend(rest);
    out.truncate(MAX_ROWS);
    Suggestions {
        rows: out,
        inline: inline.map(|(s, _)| s),
    }
}

/// Same page, ignoring a trailing slash.
fn same_page(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opensearch_suggestions() {
        let body = br#"["rust",["rust","Rust book","rust book","rustdesk","rust lang","rusty","more"],[],[]]"#;
        assert_eq!(
            parse_remote(body, "Rust"),
            vec!["Rust book", "rustdesk", "rust lang", "rusty"]
        );
        assert!(parse_remote(b"not json", "x").is_empty());
        assert!(parse_remote(br#"{"a":1}"#, "x").is_empty());
        assert_eq!(parse_remote(br#"["x",[1,null,"ok"]]"#, "x"), vec!["ok"]);
    }

    #[test]
    fn asks_the_engine_only_for_searches() {
        assert!(wants_remote("rust book"));
        assert!(wants_remote("rust"));
        assert!(wants_remote("what is 2.5 kg in lb"));
        assert!(!wants_remote("r"));
        assert!(!wants_remote("example.com"));
        assert!(!wants_remote("localhost:8765/page"));
        assert!(!wants_remote("https://a b"));
        assert!(!wants_remote("ferrix:settings"));
        assert!(!wants_remote(&"x".repeat(121)));
    }

    #[test]
    fn engine_suggestions_go_between_pages() {
        let known = [
            k("https://a.test/", "rust a", 5, false),
            k("https://b.test/", "rust b", 4, false),
            k("https://c.test/", "rust c", 3, false),
            k("https://d.test/", "rust d", 2, false),
            k("https://e.test/", "rust e", 1, false),
        ];
        let remote: Vec<String> = ["rust book", "rust lang"].map(String::from).to_vec();
        let e = SearchEngine::DuckDuckGo;
        let s = suggest("rust", &known, &remote, e, true).rows;
        let got: Vec<_> = s.iter().map(|r| r.target.as_str()).collect();
        let (book, lang, q) = (
            e.search_url("rust book"),
            e.search_url("rust lang"),
            e.search_url("rust"),
        );
        assert_eq!(
            got,
            vec![
                q.as_str(),
                "https://a.test/",
                "https://b.test/",
                "https://c.test/",
                book.as_str(),
                lang.as_str(),
                "https://d.test/",
                "https://e.test/"
            ]
        );
        assert_eq!(s[4].kind, Kind::Search);
        assert_eq!(s[4].url, "");
        // A suggestion equal to row 0 is not repeated.
        let s = suggest("rust", &[], &["rust".to_string()], e, true).rows;
        assert_eq!(s.len(), 1);
    }

    fn k(url: &'static str, title: &'static str, visits: u32, bookmarked: bool) -> Known<'static> {
        Known {
            url,
            title,
            visits,
            bookmarked,
            favicon: None,
        }
    }

    #[test]
    fn strips_scheme_and_www() {
        assert_eq!(strip_url("https://www.example.com/a"), "example.com/a");
        assert_eq!(strip_url("http://localhost:8765/"), "localhost:8765/");
        assert_eq!(strip_url("ferrix://history"), "ferrix://history");
    }

    #[test]
    fn inline_completion_prefers_most_visited_then_shortest() {
        let known = [
            k("https://example.com/deep/page", "Deep", 1, false),
            k("https://www.example.com/", "Example", 3, false),
            k("https://exact.org/", "Exact", 2, false),
        ];
        assert_eq!(
            inline_completion("exa", &known),
            Some((
                "example.com".to_string(),
                "https://www.example.com/".to_string()
            ))
        );
        // Typed case and "www." are kept.
        assert_eq!(
            inline_completion("www.EXAM", &known).unwrap().0,
            "www.EXAMple.com"
        );
        assert_eq!(
            inline_completion("example.com/d", &known).unwrap().0,
            "example.com/deep/page"
        );
        // Nothing to add, spaces, searches, unknown text.
        assert_eq!(inline_completion("example.com", &known), None);
        assert_eq!(inline_completion("exa mple", &known), None);
        assert_eq!(inline_completion("?exa", &known), None);
        assert_eq!(inline_completion("zzz", &known), None);
        assert_eq!(inline_completion("", &known), None);
    }

    #[test]
    fn inline_completion_ignores_non_web_pages() {
        let known = [k("file:///C:/notes.html", "Notes", 9, false)];
        assert_eq!(inline_completion("file", &known), None);
    }

    #[test]
    fn first_row_is_what_enter_does() {
        let e = SearchEngine::DuckDuckGo;
        let s = suggest("rust book", &[], &[], e, true).rows;
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].kind, Kind::Search);
        assert_eq!(s[0].title, "rust book");
        assert_eq!(s[0].target, e.search_url("rust book"));

        let s = suggest("example.org", &[], &[], e, true).rows;
        assert_eq!(s[0].kind, Kind::Url);
        assert_eq!(s[0].target, "https://example.org/");

        let known = [k("https://example.com/", "Example", 2, true)];
        let all = suggest("exa", &known, &[], e, true);
        assert_eq!(all.inline.as_deref(), Some("example.com"));
        let s = all.rows;
        assert_eq!(s[0].kind, Kind::Bookmark);
        assert_eq!(s[0].target, "https://example.com/");
        assert_eq!(s.len(), 1, "the completed page is not listed twice");

        assert_eq!(suggest("   ", &known, &[], e, true), Suggestions::default());
        assert_eq!(suggest("rust book", &[], &[], e, true).inline, None);
        // While deleting: no completion, row 0 opens the typed text.
        let s = suggest("exa", &known, &[], e, false);
        assert_eq!(s.inline, None);
        assert_eq!(s.rows[0].kind, Kind::Search);
        assert_eq!(s.rows[1].target, "https://example.com/");
    }

    #[test]
    fn matches_rank_by_text_visits_and_bookmarks() {
        let known = [
            k("https://news.example/", "Daily paper", 1, false),
            k("https://a.example/rust", "Learning Rust", 1, false),
            k("https://b.example/", "Rust forum", 9, false),
            k("https://c.example/", "Rustic furniture", 1, true),
            k("https://d.example/", "Cooking", 30, false),
        ];
        let s = suggest("rust", &known, &[], SearchEngine::DuckDuckGo, true).rows;
        let targets: Vec<_> = s.iter().map(|s| s.target.as_str()).collect();
        assert_eq!(s[0].kind, Kind::Search);
        assert_eq!(
            &targets[1..],
            &[
                "https://b.example/",
                "https://c.example/",
                "https://a.example/rust"
            ]
        );
        assert_eq!(s[2].kind, Kind::Bookmark);
    }

    #[test]
    fn limits_rows_and_shows_internal_pages_as_ferrix_urls() {
        let urls: Vec<String> = (0..20).map(|i| format!("https://site{i}.test/")).collect();
        let known: Vec<Known> = urls
            .iter()
            .map(|u| Known {
                url: u,
                title: "Site",
                visits: 1,
                bookmarked: false,
                favicon: None,
            })
            .collect();
        assert_eq!(
            suggest("site", &known, &[], SearchEngine::DuckDuckGo, true)
                .rows
                .len(),
            MAX_ROWS
        );
        let real = url_util::internal_to_real("ferrix://settings");
        let known = [Known {
            url: &real,
            title: "Settings",
            visits: 1,
            bookmarked: true,
            favicon: None,
        }];
        let s = suggest("settings", &known, &[], SearchEngine::DuckDuckGo, true).rows;
        assert_eq!(s[1].url, "ferrix://settings");
    }
}
