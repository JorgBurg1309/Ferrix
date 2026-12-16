//! Design tokens (phase 4, DESIGN.md §0): ui/theme.css is the one place where colors, type
//! sizes, radii, shadows and durations are defined. Scripts that run inside web pages (reader
//! view, find highlights) cannot load that file, so their `{{--name}}` placeholders are filled
//! in from it here. The tests check that no other UI file hard-codes a design value.

use crate::internal_pages::THEME_CSS;

/// Value of a token as first defined in ui/theme.css (the light / theme-independent block).
pub fn value(name: &str) -> Option<&'static str> {
    let name = name.trim_start_matches("--");
    let needle = format!("--{name}:");
    let mut from = 0;
    while let Some(i) = THEME_CSS[from..].find(&needle) {
        let at = from + i;
        let before = THEME_CSS[..at].chars().next_back();
        // `--fs-sm:` must not match `--x-fs-sm:`.
        if before.is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_')) {
            let rest = &THEME_CSS[at + needle.len()..];
            let end = rest.find([';', '}']).unwrap_or(rest.len());
            return Some(rest[..end].trim());
        }
        from = at + needle.len();
    }
    None
}

/// Replace every `{{--name}}` placeholder with the token's value (unknown names stay as-is).
pub fn inline(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find("{{--") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("}}") {
            Some(j) => {
                let name = &after[..j];
                match value(name) {
                    Some(v) => out.push_str(v),
                    None => out.push_str(&rest[i..i + 2 + j + 2]),
                }
                rest = &after[j + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Literal design values in UI source text, one message per finding (used by the tests).
#[cfg(test)]
pub fn hard_coded(file: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        // Alpha masks use black/white as opacity, not as colors.
        if line.contains("mask") {
            continue;
        }
        let mut report =
            |what: &str| found.push(format!("{file}:{}: {what}: {}", n + 1, line.trim()));
        if let Some(c) = hex_color(line) {
            report(&format!("color {c}"));
        }
        if line.contains("rgb(") || line.contains("rgba(") {
            report("rgb() color");
        }
        for prop in ["font-size:", "border-radius:", "font-weight:", "font:"] {
            let mut from = 0;
            while let Some(i) = line[from..].find(prop) {
                let at = from + i;
                // `-webkit-font-size:` etc. are not in use; skip `xfont:`-like matches.
                let prev = line[..at].chars().next_back();
                let v = line[at + prop.len()..].trim_start();
                from = at + prop.len();
                if prev.is_some_and(|c| c.is_alphanumeric() || c == '-') {
                    continue;
                }
                let first: String = v
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                if first.is_empty() {
                    continue;
                }
                let unit = &v[first.len()..];
                let bad = match prop {
                    "font-weight:" => true,
                    "border-radius:" => unit.starts_with("px") && first != "0",
                    // font: 600 13px/... or font: 13px ...
                    _ => unit.starts_with("px") || unit.starts_with(' '),
                };
                if bad {
                    report(&format!("literal {}", prop.trim_end_matches(':')));
                }
            }
        }
        if ms_literal(line) {
            report("literal duration (ms)");
        }
    }
    found
}

/// `#RGB`, `#RRGGBB` (and alpha forms) used as a value: after `:`, `,`, `(` or a space that
/// follows one of those — not an id selector or an HTML entity.
#[cfg(test)]
fn hex_color(line: &str) -> Option<String> {
    let b = line.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c != b'#' {
            continue;
        }
        let run: String = line[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !matches!(run.len(), 3 | 4 | 6 | 8) || !run.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let before = &line[..i];
        let prev = before.trim_end().chars().next_back();
        // After a comma only inside a function (`gradient(90deg, #000)`), not in a selector list.
        let in_call = before.matches('(').count() > before.matches(')').count();
        if matches!(prev, Some(':' | '(' | '=' | '"' | '\'')) || (prev == Some(',') && in_call) {
            return Some(format!("#{run}"));
        }
    }
    None
}

/// A number followed by `ms` (e.g. `120ms`), not part of a word or token name.
#[cfg(test)]
fn ms_literal(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit()
            && (i == 0
                || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'-' || b[i - 1] == b'_'))
        {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if line[j..].starts_with("ms")
                && !line[j + 2..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric())
            {
                return true;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every UI file except ui/theme.css (the token file itself).
    const UI_FILES: &[(&str, &str)] = &[
        ("ui/shell.html", include_str!("../ui/shell.html")),
        ("ui/menu.html", include_str!("../ui/menu.html")),
        ("ui/pagemenu.html", include_str!("../ui/pagemenu.html")),
        ("ui/tabmenu.html", include_str!("../ui/tabmenu.html")),
        ("ui/groupmenu.html", include_str!("../ui/groupmenu.html")),
        ("ui/popups.html", include_str!("../ui/popups.html")),
        ("ui/permission.html", include_str!("../ui/permission.html")),
        ("ui/siteinfo.html", include_str!("../ui/siteinfo.html")),
        ("ui/dlpanel.html", include_str!("../ui/dlpanel.html")),
        ("ui/tabsearch.html", include_str!("../ui/tabsearch.html")),
        ("ui/omnibox.html", include_str!("../ui/omnibox.html")),
        ("ui/hovercard.html", include_str!("../ui/hovercard.html")),
        ("ui/content.js", include_str!("../ui/content.js")),
        ("ui/find.js", include_str!("../ui/find.js")),
        ("ui/reader.js", include_str!("../ui/reader.js")),
        ("ui/shortcuts.js", include_str!("../ui/shortcuts.js")),
        ("ui/icons.js", include_str!("../ui/icons.js")),
        (
            "ui/pages/common.css",
            include_str!("../ui/pages/common.css"),
        ),
        ("ui/pages/common.js", include_str!("../ui/pages/common.js")),
        (
            "ui/pages/newtab.html",
            include_str!("../ui/pages/newtab.html"),
        ),
        (
            "ui/pages/history.html",
            include_str!("../ui/pages/history.html"),
        ),
        (
            "ui/pages/bookmarks.html",
            include_str!("../ui/pages/bookmarks.html"),
        ),
        (
            "ui/pages/downloads.html",
            include_str!("../ui/pages/downloads.html"),
        ),
        (
            "ui/pages/settings.html",
            include_str!("../ui/pages/settings.html"),
        ),
        (
            "ui/pages/shortcuts.html",
            include_str!("../ui/pages/shortcuts.html"),
        ),
        (
            "ui/pages/extensions.html",
            include_str!("../ui/pages/extensions.html"),
        ),
        (
            "ui/pages/engines.html",
            include_str!("../ui/pages/engines.html"),
        ),
        (
            "ui/pages/error.html",
            include_str!("../ui/pages/error.html"),
        ),
    ];

    #[test]
    fn reads_token_values() {
        assert_eq!(value("--fs-sm"), Some("13px"));
        assert_eq!(value("r-pill"), Some("999px"));
        assert_eq!(value("--accent"), Some("#B24E22"));
        assert_eq!(value("--nope"), None);
        assert_eq!(inline("a{{--r-btn}}b{{--nope}}c"), "a8pxb{{--nope}}c");
    }

    #[test]
    fn content_scripts_have_no_unknown_placeholders() {
        for (name, src) in [
            ("ui/reader.js", include_str!("../ui/reader.js")),
            ("ui/find.js", include_str!("../ui/find.js")),
        ] {
            let out = inline(src);
            assert!(
                !out.contains("{{--"),
                "{name}: unresolved token placeholder"
            );
        }
    }

    #[test]
    fn finds_hard_coded_values() {
        assert!(!hard_coded("x", "a { color: #B24E22; }").is_empty());
        assert!(!hard_coded("x", "a { font-size: 13px; }").is_empty());
        assert!(!hard_coded("x", "a { transition: opacity 120ms; }").is_empty());
        assert!(!hard_coded("x", "a { border-radius: 6px; }").is_empty());
        assert!(!hard_coded("x", "a { font: 600 12px var(--font); }").is_empty());
        assert!(
            hard_coded(
                "x",
                "#add, #bad { color: var(--text); border-radius: 50%; }"
            )
            .is_empty()
        );
        assert!(
            hard_coded(
                "x",
                "a { transition: opacity var(--dur-fast); font-size: .85em; }"
            )
            .is_empty()
        );
        assert!(hard_coded("x", "'&#39;' + id").is_empty());
    }

    /// D2.3: design values live in ui/theme.css only.
    #[test]
    fn ui_files_use_design_tokens() {
        let found: Vec<String> = UI_FILES
            .iter()
            .flat_map(|(name, text)| hard_coded(name, text))
            .collect();
        assert!(
            found.is_empty(),
            "hard-coded design values:\n{}",
            found.join("\n")
        );
    }

    /// The window backdrop Rust paints (solid windows, caption strip) is the theme's --bg.
    #[test]
    fn rust_backdrop_matches_theme() {
        use crate::contrast::{parse_hex, tokens};
        for (sel, dark, private) in [
            (":root", false, false),
            (":root.dark", true, false),
            (":root.private", false, true),
        ] {
            let t = tokens(THEME_CSS, sel);
            let bg = t.iter().find(|(k, _)| k == "bg").map(|(_, c)| *c).unwrap();
            assert_eq!(crate::window::backdrop_rgb(dark, private), bg, "{sel}");
        }
        assert_eq!(parse_hex("#16191B"), Some((0x16, 0x19, 0x1B)));
    }

    /// One icon size grid (DESIGN.md §7): 14 (inside mini buttons), 16, 18, 24, 32.
    #[test]
    fn icons_use_the_size_grid() {
        let allowed = ["14", "16", "18", "24", "32"];
        for (name, text) in UI_FILES {
            for pat in ["fxIcon(", "data-size=\""] {
                let mut from = 0;
                while let Some(i) = text[from..].find(pat) {
                    let at = from + i + pat.len();
                    from = at;
                    let seg = &text[at..text.len().min(at + 60)];
                    // fxIcon("name", 16 ...) -> the number after the first comma
                    let num: String = if pat == "fxIcon(" {
                        match seg.find(',') {
                            Some(c) if !seg[..c].contains(')') => seg[c + 1..]
                                .trim_start()
                                .chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect(),
                            _ => String::new(),
                        }
                    } else {
                        seg.chars().take_while(|c| c.is_ascii_digit()).collect()
                    };
                    assert!(
                        num.is_empty() || allowed.contains(&num.as_str()),
                        "{name}: icon size {num} is not on the grid"
                    );
                }
            }
        }
    }

    /// Every tab is one height, the `--h-tab` token: a rule whose selector ends at a tab
    /// (`.tab`, `.tab.pinned`, `.gtrack .tab`, `:root.vertical .tab.active`…) may set
    /// `height` only to `var(--h-tab)`. Separate values let grouped and ungrouped tabs drift.
    #[test]
    fn every_tab_uses_the_tab_height_token() {
        let css = include_str!("../ui/shell.html");
        let mut checked = 0;
        for rule in css.split('}') {
            let Some((sel, body)) = rule.split_once('{') else {
                continue;
            };
            let sel = sel.lines().last().unwrap_or("").trim();
            for one in sel.split(',') {
                // The last compound selector names the element the rule styles.
                let last = one.split_whitespace().last().unwrap_or("");
                let base = last.split(':').next().unwrap_or("");
                let is_tab = base == ".tab" || base.starts_with(".tab.");
                for decl in body.split(';') {
                    let Some((k, v)) = decl.split_once(':') else {
                        continue;
                    };
                    if is_tab && k.trim() == "height" {
                        checked += 1;
                        assert_eq!(v.trim(), "var(--h-tab)", "tab height in `{one}`");
                    }
                }
            }
        }
        assert!(checked >= 1, "no tab height rule found");
    }

    /// The popup webviews' shadow margins are the same in Rust (bounds) and CSS (padding).
    #[test]
    fn popup_margins_match_the_css() {
        use crate::window::{POP_MB, POP_MT, POP_MX};
        let css = include_str!("../ui/theme.css");
        let line = format!("--pop-mt: {POP_MT}px; --pop-mx: {POP_MX}px; --pop-mb: {POP_MB}px;");
        assert!(css.contains(&line), "theme.css should have `{line}`");
    }

    /// Shadows with blur (elevation) come only from the `--shadow-*` tokens in theme.css; other
    /// files may only draw blur-free rings and lines (`inset 0 0 0 1px var(--border)`).
    #[test]
    fn blurred_shadows_come_from_tokens() {
        for &(name, src) in UI_FILES {
            for (i, line) in src.lines().enumerate() {
                let Some(at) = line.find("box-shadow:") else {
                    continue;
                };
                let value = line[at + "box-shadow:".len()..]
                    .split([';', '}', '"'])
                    .next()
                    .unwrap_or("");
                for layer in value.split(", ") {
                    let layer = layer.trim().trim_end_matches("!important").trim();
                    if layer.is_empty() || layer == "none" || layer.starts_with("var(--") {
                        continue;
                    }
                    let lengths: Vec<&str> = layer
                        .split_whitespace()
                        .filter(|w| *w != "inset" && !w.starts_with("var("))
                        .collect();
                    let blur = lengths.get(2).copied().unwrap_or("0");
                    assert!(
                        blur == "0" || blur == "0px",
                        "{name}:{}: blurred shadow `{layer}` must be a --shadow-* token",
                        i + 1
                    );
                }
            }
        }
    }
}
