// SPDX-License-Identifier: GPL-3.0-or-later
//! Tab search (Ctrl+Shift+A): rank open tabs and recently closed tabs against a query.
//!
//! Every word of the query must appear (case-insensitive) in the title or the URL.
//! Matches in the title rank above matches in the URL, and matches at the start of a
//! word rank above matches in the middle of one. Ties keep the input order (current
//! window first, then strip order), so an empty query lists everything as it is.

/// Score of one entry, or `None` when it does not match.
pub fn score(query: &str, title: &str, url: &str) -> Option<u32> {
    let title = title.to_lowercase();
    let url = url.to_lowercase();
    let mut total = 0;
    for word in query.to_lowercase().split_whitespace() {
        total += word_score(word, &title).max(word_score(word, &url) / 3);
        if word_score(word, &title) == 0 && word_score(word, &url) == 0 {
            return None;
        }
    }
    Some(total)
}

fn word_score(word: &str, text: &str) -> u32 {
    let mut best = 0;
    for (i, _) in text.match_indices(word) {
        let at_word_start = text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let s = if i == 0 {
            12
        } else if at_word_start {
            8
        } else {
            4
        };
        best = best.max(s);
    }
    best
}

/// Indices of the matching entries (`(title, url)` pairs), best first.
pub fn rank(query: &str, entries: &[(&str, &str)]) -> Vec<usize> {
    let mut hits: Vec<(usize, u32)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, (t, u))| score(query, t, u).map(|s| (i, s)))
        .collect();
    // Stable: equal scores keep their order.
    hits.sort_by_key(|a| std::cmp::Reverse(a.1));
    hits.into_iter().map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_match() {
        assert!(
            score(
                "rust book",
                "The Rust Book",
                "https://doc.rust-lang.org/book/"
            )
            .is_some()
        );
        assert!(score("rust cook", "The Rust Book", "https://doc.rust-lang.org/").is_none());
        assert!(score("lang", "The Rust Book", "https://doc.rust-lang.org/").is_some());
        assert_eq!(score("", "x", "y"), Some(0));
        assert_eq!(score("   ", "x", "y"), Some(0));
    }

    #[test]
    fn title_and_word_starts_rank_higher() {
        let entries = [
            ("Weather", "https://example.com/news"), // URL match only
            ("Breaking news", "https://a.com/"),     // word start in title
            ("Newsletter", "https://b.com/"),        // title start
            ("Renews", "https://c.com/"),            // middle of a word
            ("Mail", "https://d.com/"),              // no match
        ];
        assert_eq!(rank("news", &entries), vec![2, 1, 3, 0]);
    }

    #[test]
    fn empty_query_keeps_order_and_case_is_ignored() {
        let entries = [("B", "https://b/"), ("A", "https://a/")];
        assert_eq!(rank("", &entries), vec![0, 1]);
        assert_eq!(rank("A", &[("x", "https://AA/"), ("a", "")]), vec![1, 0]);
    }
}
