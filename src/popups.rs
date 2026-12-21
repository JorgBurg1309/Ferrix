// SPDX-License-Identifier: GPL-3.0-or-later
//! Pop-up blocker: a page may open a new window/tab only in answer to a click or key
//! press (WebView2 tells whether a request was user initiated), unless the user allowed
//! pop-ups for its site.

/// At most this many blocked pop-ups are remembered per page (the address bar offers
/// to open them).
pub const MAX_REMEMBERED: usize = 10;

/// Whether to block a new-window request. `user_initiated`: from WebView2 (None when
/// unknown: then it is let through, as before the blocker existed).
pub fn should_block(user_initiated: Option<bool>, site_allowed: bool) -> bool {
    !site_allowed && user_initiated == Some(false)
}

/// Remember a blocked pop-up's address for the page (newest last, no repeats, capped).
pub fn remember(list: &mut Vec<String>, url: &str) {
    list.retain(|u| u != url);
    list.push(url.to_string());
    if list.len() > MAX_REMEMBERED {
        list.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_only_unrequested_popups() {
        assert!(should_block(Some(false), false));
        assert!(!should_block(Some(true), false), "the user clicked");
        assert!(!should_block(Some(false), true), "site allowed");
        assert!(!should_block(None, false), "unknown");
    }

    #[test]
    fn remembers_a_short_list() {
        let mut l = Vec::new();
        for i in 0..12 {
            remember(&mut l, &format!("https://a.test/{i}"));
        }
        remember(&mut l, "https://a.test/5");
        assert_eq!(l.len(), MAX_REMEMBERED);
        assert_eq!(l.last().unwrap(), "https://a.test/5");
        assert_eq!(l.iter().filter(|u| u.ends_with("/5")).count(), 1);
        assert_eq!(l[0], "https://a.test/2");
    }
}
