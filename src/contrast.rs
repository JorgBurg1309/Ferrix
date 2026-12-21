// SPDX-License-Identifier: GPL-3.0-or-later
//! WCAG contrast checks for the theme tokens in ui/theme.css (item 39). Test-only logic: the
//! tokens are parsed from the stylesheet so a color change that breaks contrast fails `cargo test`.

/// Relative luminance of an sRGB color (WCAG 2.x).
pub fn luminance(rgb: (u8, u8, u8)) -> f64 {
    let ch = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(rgb.0) + 0.7152 * ch(rgb.1) + 0.0722 * ch(rgb.2)
}

/// Contrast ratio between two colors, 1.0 ..= 21.0.
pub fn ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// `#RRGGBB` or `#RGB`.
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().strip_prefix('#')?;
    let byte = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
    match h.len() {
        6 => Some((byte(0, 2)?, byte(2, 2)?, byte(4, 2)?)),
        3 => {
            let d = |i| byte(i, 1).map(|v| v * 17);
            Some((d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

/// The hex-valued custom properties declared in the top-level rules whose selector list contains
/// `selector` (e.g. `:root`, `:root.dark`), in source order (later rules win on lookup).
pub fn tokens(css: &str, selector: &str) -> Vec<(String, (u8, u8, u8))> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(open) = rest.find('{') {
        let sel = rest[..open].rsplit(['}', '/']).next().unwrap_or("").trim();
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let body = &rest[open + 1..open + close];
        if sel.split(',').any(|s| s.trim() == selector) {
            out.extend(body.split(';').filter_map(|decl| {
                let (k, v) = decl.split_once(':')?;
                let k = k.rsplit("*/").next().unwrap_or(k).trim();
                k.starts_with("--")
                    .then(|| parse_hex(v).map(|c| (k[2..].to_string(), c)))
                    .flatten()
            }));
        }
        rest = &rest[open + close + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSS: &str = include_str!("../ui/theme.css");

    #[test]
    fn ratio_matches_known_values() {
        assert!((ratio((0, 0, 0), (255, 255, 255)) - 21.0).abs() < 0.01);
        assert!((ratio((119, 119, 119), (255, 255, 255)) - 4.48).abs() < 0.01);
        assert_eq!(parse_hex("#fff"), Some((255, 255, 255)));
        assert_eq!(parse_hex("#B24E22"), Some((0xB2, 0x4E, 0x22)));
        assert_eq!(parse_hex("red"), None);
    }

    #[test]
    fn parses_theme_tokens() {
        let light = tokens(CSS, ":root");
        assert!(light.iter().any(|(k, _)| k == "text"));
        assert!(!tokens(CSS, ":root.dark").is_empty());
        assert!(!tokens(CSS, ":root.private").is_empty());
    }

    /// WCAG AA: 4.5:1 for text, 3:1 for focus rings and other UI parts.
    #[test]
    fn themes_meet_wcag_aa() {
        let text_pairs = [
            ("text", "bg"),
            ("text", "surface"),
            ("text", "surface-2"),
            ("text", "surface-3"),
            ("text-muted", "bg"),
            ("text-muted", "surface"),
            ("text-muted", "surface-2"),
            ("on-accent", "accent"),
            ("accent", "surface"),
            ("danger", "surface"),
            ("warning", "surface"),
            ("text", "accent-soft"),
            // Refresh: page canvas, Bead pill, Ferrix chip, letter favicons.
            ("text", "page-bg"),
            ("text-muted", "page-bg"),
            ("text-muted", "track"),
            ("secondary-strong", "secondary-soft"),
            ("accent-hover", "accent-soft"),
            ("lf-0-fg", "lf-0-bg"),
            ("lf-1-fg", "lf-1-bg"),
            ("lf-2-fg", "lf-2-bg"),
            ("lf-3-fg", "lf-3-bg"),
            ("lf-4-fg", "lf-4-bg"),
            ("lf-5-fg", "lf-5-bg"),
            ("lf-6-fg", "lf-6-bg"),
            ("lf-7-fg", "lf-7-bg"),
        ];
        let ui_pairs = [
            ("focus", "bg"),
            ("focus", "surface"),
            ("secondary", "surface"),
        ];
        // Group chips: the name is drawn in --on-grp on the group color.
        let groups: Vec<(String, String)> = [
            "blue", "red", "yellow", "green", "pink", "purple", "cyan", "orange", "grey",
        ]
        .iter()
        .map(|g| ("on-grp".to_string(), format!("grp-{g}")))
        .collect();
        let groups: Vec<(&str, &str)> = groups
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let mut failures = Vec::new();
        for theme in [":root", ":root.dark", ":root.private"] {
            let t = tokens(CSS, theme);
            let get = |k: &str| t.iter().rev().find(|(n, _)| n == k).map(|(_, c)| *c);
            for (pairs, min) in [
                (&text_pairs[..], 4.5),
                (&groups[..], 4.5),
                (&ui_pairs[..], 3.0),
            ] {
                for (fg, bg) in pairs {
                    let (Some(f), Some(b)) = (get(fg), get(bg)) else {
                        failures.push(format!("{theme}: missing --{fg} or --{bg}"));
                        continue;
                    };
                    let r = ratio(f, b);
                    if r < min {
                        failures.push(format!("{theme}: --{fg} on --{bg} is {r:.2}, needs {min}"));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Dark and private tabs: every step a little brighter than the one below it (backdrop, idle
    /// tab, hovered tab, active tab), with readable titles on each; the dark block for pages
    /// that follow the system (prefers-color-scheme) uses the same tab steps as `.dark`.
    #[test]
    fn dark_tabs_step_up_to_the_active_one() {
        let mut failures = Vec::new();
        for theme in [":root.dark", ":root.private"] {
            let t = tokens(CSS, theme);
            let get = |k: &str| {
                t.iter()
                    .rev()
                    .find(|(n, _)| n == k)
                    .map_or_else(|| panic!("{theme}: missing --{k}"), |(_, c)| *c)
            };
            let steps = ["bg", "tab-idle", "tab-idle-hover", "tab-active"];
            for w in steps.windows(2) {
                let (lo, hi) = (luminance(get(w[0])), luminance(get(w[1])));
                if hi <= lo || ratio(get(w[0]), get(w[1])) < 1.08 {
                    failures.push(format!(
                        "{theme}: --{} is not clearly brighter than --{}",
                        w[1], w[0]
                    ));
                }
            }
            for (fg, bg) in [
                ("text-muted", "tab-idle"),
                ("text", "tab-idle-hover"),
                ("text", "tab-active"),
                ("text", "tab-active-side"),
            ] {
                let r = ratio(get(fg), get(bg));
                if r < 4.5 {
                    failures.push(format!("{theme}: --{fg} on --{bg} is {r:.2}, needs 4.5"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        let tab_lines = |block: &str| -> Vec<String> {
            block
                .lines()
                .map(str::trim)
                .filter(|l| l.starts_with("--tab-"))
                .map(str::to_string)
                .collect()
        };
        let dark = &CSS[CSS.find(":root.dark {").unwrap()..];
        let dark = &dark[..dark.find("\n}").unwrap()];
        let system = &CSS[CSS.find("@media (prefers-color-scheme: dark)").unwrap()..];
        let system = &system[..system.find("\n}").unwrap()];
        assert!(!tab_lines(dark).is_empty());
        assert_eq!(
            tab_lines(dark),
            tab_lines(system),
            "system dark tab tokens differ"
        );
    }

    /// Content-side palettes (reader view, find highlights) and the solid danger button.
    #[test]
    fn content_palettes_meet_wcag_aa() {
        let t = tokens(CSS, ":root");
        let get = |k: &str| {
            t.iter()
                .find(|(n, _)| n == k)
                .map_or_else(|| panic!("missing --{k}"), |(_, c)| *c)
        };
        let mut pairs = vec![
            ("find-text", "find-match", 4.5),
            ("find-text", "find-active", 4.5),
            ("on-danger-solid", "danger-solid", 4.5),
        ];
        let names: Vec<(String, String, String)> = ["light", "sepia", "dark"]
            .iter()
            .map(|m| {
                (
                    format!("reader-{m}-fg"),
                    format!("reader-{m}-muted"),
                    format!("reader-{m}-link"),
                )
            })
            .collect();
        let bgs: Vec<String> = ["light", "sepia", "dark"]
            .iter()
            .map(|m| format!("reader-{m}-bg"))
            .collect();
        for ((fg, muted, link), bg) in names.iter().zip(&bgs) {
            pairs.push((fg, bg, 4.5));
            pairs.push((muted, bg, 4.5));
            pairs.push((link, bg, 4.5));
        }
        let failures: Vec<String> = pairs
            .iter()
            .filter_map(|(fg, bg, min)| {
                let r = ratio(get(fg), get(bg));
                (r < *min).then(|| format!("--{fg} on --{bg} is {r:.2}, needs {min}"))
            })
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// The new tab's Sunset scene (assets/newtab/sunset.svg, ui/pages/newtab.html): the light
    /// text (#F3EEE7) on the sky, and on the dark glass of tiles and pills wherever they can sit
    /// (sky, sun, waves), meets WCAG AA (4.5:1).
    #[test]
    fn sunset_new_tab_text_meets_wcag_aa() {
        let theme = include_str!("../ui/theme.css");
        let svg = include_str!("../assets/newtab/sunset.svg");
        let text = (0xF3, 0xEE, 0xE7);
        assert!(
            theme.contains("--sunset-text: #F3EEE7;"),
            "light text changed: update this test"
        );
        for c in ["#0B3D44", "#C8622F", "#1A7F86", "#136670", "#0D4F57"] {
            assert!(
                svg.contains(c),
                "{c} is no longer in the artwork: update this test"
            );
        }
        // Tiles and pills: rgba(6, 36, 41, a) over each background, a = 0.55 (rest) / 0.72 (hover).
        assert!(
            theme.contains("--sunset-glass: rgba(6, 36, 41, 0.55);")
                && theme.contains("--sunset-glass-hover: rgba(6, 36, 41, 0.72);")
        );
        let over = |top: (u8, u8, u8), a: f64, bg: (u8, u8, u8)| {
            let mix = |t: u8, b: u8| (f64::from(t) * a + f64::from(b) * (1.0 - a)).round() as u8;
            (mix(top.0, bg.0), mix(top.1, bg.1), mix(top.2, bg.2))
        };
        // The artwork is muted by --sunset-dim (light mode, dark mode).
        assert!(
            theme.contains("--sunset-dim: rgba(70, 74, 74, 0.25);")
                && theme.contains("--sunset-dim: rgba(22, 25, 27, 0.55);")
        );
        for (dim, da) in [((70, 74, 74), 0.25), ((22, 25, 27), 0.55)] {
            let muted = |c: &str| over(dim, da, parse_hex(c).unwrap());
            // Wordmark and empty space: straight on the sky.
            let r = ratio(text, muted("#0B3D44"));
            assert!(r >= 4.5, "text on sky {r:.2}");
            // (Never over the white glint: the layout keeps tiles below it, newtab.html placeScene.)
            for c in ["#0B3D44", "#C8622F", "#1A7F86", "#136670", "#0D4F57"] {
                for a in [0.55, 0.72] {
                    let r = ratio(text, over((6, 36, 41), a, muted(c)));
                    assert!(r >= 4.5, "text on glass {a} over {c}: {r:.2}");
                }
            }
        }
    }
}
