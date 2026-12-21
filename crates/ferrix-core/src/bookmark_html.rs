// SPDX-License-Identifier: GPL-3.0-or-later
//! Bookmarks as an HTML file in the "Netscape bookmark file" format that every browser can
//! export and import. Ferrix keeps one flat list, so folders in an imported file are flattened
//! (in file order), and an export puts every bookmark in a bookmarks bar folder.

use crate::bookmarks::Bookmark;

/// A bookmark read from a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub title: String,
    pub url: String,
    /// When it was added, in milliseconds since 1970 (the file has seconds).
    pub added_ms: Option<i64>,
    /// A data: URL icon, when the file has one.
    pub icon: Option<String>,
}

/// Addresses worth importing (no javascript:, place: or browser-internal addresses).
fn importable(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    ["http://", "https://", "ftp://", "file://"]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// Read every link (`<A HREF=...>title</A>`) of a bookmark file, in order. Duplicates (same
/// address) are kept once; addresses that are not web or file addresses are skipped.
pub fn parse(html: &str) -> Vec<Imported> {
    let lower = html.to_ascii_lowercase();
    let mut out: Vec<Imported> = Vec::new();
    let mut pos = 0;
    while let Some(start) = find_tag(&lower, pos, "<a") {
        let Some(tag_end) = lower[start..].find('>').map(|i| start + i) else {
            break;
        };
        let attrs = &html[start + 2..tag_end];
        let close = lower[tag_end..]
            .find("</a")
            .map_or(html.len(), |i| tag_end + i);
        pos = close.max(tag_end + 1);
        let Some(url) = attr(attrs, "href").map(|u| decode_entities(&u)) else {
            continue;
        };
        let url = url.trim().to_string();
        if !importable(&url) || out.iter().any(|b| b.url == url) {
            continue;
        }
        let text = decode_entities(&strip_tags(&html[tag_end + 1..close]));
        let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let added_ms = attr(attrs, "add_date")
            .and_then(|d| d.trim().parse::<i64>().ok())
            .filter(|&s| s > 0)
            .map(|s| s.saturating_mul(1000));
        let icon = attr(attrs, "icon").filter(|i| i.starts_with("data:image/"));
        out.push(Imported {
            title: if title.is_empty() { url.clone() } else { title },
            url,
            added_ms,
            icon,
        });
    }
    out
}

/// Next `<a` tag (followed by whitespace) at or after `from` in the lower-cased text.
fn find_tag(lower: &str, from: usize, tag: &str) -> Option<usize> {
    let mut at = from;
    while let Some(i) = lower.get(at..)?.find(tag) {
        let p = at + i;
        let next = lower[p + tag.len()..].chars().next();
        if next.is_some_and(char::is_whitespace) {
            return Some(p);
        }
        at = p + tag.len();
    }
    None
}

/// The value of attribute `name` (lower case) in a tag's attribute text; quoted or bare.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let lower = attrs.to_ascii_lowercase();
    let mut i = 0;
    while i < bytes.len() {
        // Attribute name.
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let this = &lower[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = None;
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                let s = i + 1;
                let e = attrs[s..].find(q as char).map_or(attrs.len(), |n| s + n);
                value = Some(attrs[s..e].to_string());
                i = e + 1;
            } else {
                let s = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = Some(attrs[s..i].to_string());
            }
        }
        if this == name {
            return value;
        }
        if name_start == i {
            i += 1;
        }
    }
    None
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// Decode the HTML entities bookmark files use (named basics and numeric ones).
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => n.parse().ok(),
                    }?;
                    char::from_u32(code)
                }
            }?;
            Some((c, e))
        });
        if let Some((c, e)) = decoded {
            out.push(c);
            rest = &rest[e + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The bookmark file for these bookmarks (all in one bookmarks bar folder). `now_ms` dates the
/// folder.
pub fn export(items: &[Bookmark], now_ms: i64) -> String {
    let now = now_ms / 1000;
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
<!-- This is an automatically generated file.\n     It will be read and overwritten.\n     DO NOT EDIT! -->\n\
<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    out.push_str(&format!(
        "    <DT><H3 ADD_DATE=\"{now}\" LAST_MODIFIED=\"{now}\" PERSONAL_TOOLBAR_FOLDER=\"true\">Bookmarks bar</H3>\n    <DL><p>\n"
    ));
    for b in items {
        let mut line = format!("        <DT><A HREF=\"{}\"", escape(&b.url));
        if b.created > 0 {
            line.push_str(&format!(" ADD_DATE=\"{}\"", b.created / 1000));
        }
        if let Some(icon) = b
            .favicon
            .as_deref()
            .filter(|i| i.starts_with("data:image/"))
        {
            line.push_str(&format!(" ICON=\"{}\"", escape(icon)));
        }
        line.push_str(&format!(">{}</A>\n", escape(&b.title)));
        out.push_str(&line);
    }
    out.push_str("    </DL><p>\n</DL><p>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1700000000" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://www.rust-lang.org/" ADD_DATE="1700000001" ICON="data:image/png;base64,AAAA">Rust &amp; friends</A>
        <DT><H3>Folder</H3>
        <DL><p>
            <DT><a href='https://example.com/a?x=1&amp;y=2'>Ex&#x41;mple
              A</a>
            <DT><A HREF="javascript:alert(1)">Bookmarklet</A>
        </DL><p>
    </DL><p>
    <DT><A HREF="https://www.rust-lang.org/">Duplicate</A>
    <DT><A HREF="place:sort=8">Recent</A>
    <DT><A HREF="https://empty.test/"></A>
    <DT><ABBR>not a link</ABBR>
</DL><p>
"#;

    #[test]
    fn parses_links_in_order_and_flattens_folders() {
        let b = parse(SAMPLE);
        let urls: Vec<_> = b.iter().map(|b| b.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://www.rust-lang.org/",
                "https://example.com/a?x=1&y=2",
                "https://empty.test/"
            ]
        );
        assert_eq!(b[0].title, "Rust & friends");
        assert_eq!(b[0].added_ms, Some(1_700_000_001_000));
        assert_eq!(b[0].icon.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(b[1].title, "ExAmple A");
        assert_eq!(b[1].added_ms, None);
        assert_eq!(b[2].title, "https://empty.test/");
    }

    #[test]
    fn garbage_gives_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("<html><body>hello <a").is_empty());
        assert!(parse("<a href=\"https://x.test/\"").is_empty());
    }

    #[test]
    fn entities() {
        assert_eq!(
            decode_entities("a &amp; b &lt;c&gt; &#233; &#xE9;"),
            "a & b <c> é é"
        );
        assert_eq!(decode_entities("AT&T & co"), "AT&T & co");
        assert_eq!(decode_entities("&bogus;"), "&bogus;");
    }

    #[test]
    fn export_round_trips() {
        let items = vec![
            Bookmark {
                id: 1,
                title: "A <b> & \"c\"".into(),
                url: "https://a.test/?q=1&r=2".into(),
                favicon: Some("data:image/png;base64,QQ==".into()),
                created: 1_700_000_000_123,
                guid: String::new(),
                modified: 0,
            },
            Bookmark {
                id: 2,
                title: "Two".into(),
                url: "http://b.test/".into(),
                favicon: Some("https://b.test/favicon.ico".into()),
                created: 0,
                guid: String::new(),
                modified: 0,
            },
        ];
        let html = export(&items, 1_800_000_000_000);
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(html.contains("PERSONAL_TOOLBAR_FOLDER=\"true\""));
        assert!(
            !html.contains("https://b.test/favicon.ico"),
            "only data: icons"
        );
        let back = parse(&html);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].title, "A <b> & \"c\"");
        assert_eq!(back[0].url, "https://a.test/?q=1&r=2");
        assert_eq!(back[0].added_ms, Some(1_700_000_000_000));
        assert_eq!(back[0].icon.as_deref(), Some("data:image/png;base64,QQ=="));
        assert_eq!((back[1].title.as_str(), back[1].added_ms), ("Two", None));
    }
}
