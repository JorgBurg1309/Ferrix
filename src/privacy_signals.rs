// SPDX-License-Identifier: GPL-3.0-or-later
//! "Do Not Track" and Global Privacy Control: when the setting is on, every request
//! carries `DNT: 1` and `Sec-GPC: 1`, and pages see `navigator.doNotTrack == "1"` and
//! `navigator.globalPrivacyControl == true`.

/// Request headers to add when the signals are on.
pub const HEADERS: [(&str, &str); 2] = [("DNT", "1"), ("Sec-GPC", "1")];

/// Script run in every page (and frame) before its own scripts. Later copies win, so a
/// tab can be switched by adding the script again.
pub fn init_script(on: bool) -> String {
    let dnt = if on { "\"1\"" } else { "null" };
    let gpc = if on { "true" } else { "false" };
    format!(
        "(()=>{{try{{const p=Navigator.prototype;\
Object.defineProperty(p,'doNotTrack',{{configurable:true,enumerable:true,get(){{return {dnt};}}}});\
Object.defineProperty(p,'globalPrivacyControl',{{configurable:true,enumerable:true,get(){{return {gpc};}}}});\
}}catch(e){{}}}})();"
    )
}

/// Whether a request should get the headers: only web requests, not Ferrix's own pages.
pub fn applies_to(uri: &str) -> bool {
    let lower = uri.get(..8).unwrap_or(uri).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_reflects_setting() {
        let on = init_script(true);
        assert!(on.contains("return \"1\";"));
        assert!(on.contains("return true;"));
        let off = init_script(false);
        assert!(off.contains("return null;"));
        assert!(off.contains("return false;"));
        assert!(on.contains("configurable:true"));
    }

    #[test]
    fn headers_only_for_web_requests() {
        assert!(applies_to("https://example.com/"));
        assert!(applies_to("HTTP://example.com/"));
        assert!(!applies_to("ferrix://newtab/"));
        assert!(!applies_to("data:text/html,x"));
        assert!(!applies_to("http"));
        assert_eq!(HEADERS[0], ("DNT", "1"));
        assert_eq!(HEADERS[1], ("Sec-GPC", "1"));
    }
}
