//! Tab groups: named, colored, collapsible runs of adjacent tabs.
//!
//! The window keeps a list of [`TabGroup`]s; each tab stores the id of its group. The
//! functions here are pure (they work on the per-tab group ids in strip order) so the
//! rules can be unit tested: members of a group stay next to each other, and empty
//! groups disappear.

use serde::{Deserialize, Serialize};

pub type GroupId = u32;

/// Group colors, in the order new groups use them.
pub const COLORS: [&str; 9] = [
    "blue", "red", "yellow", "green", "pink", "purple", "cyan", "orange", "grey",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: GroupId,
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub collapsed: bool,
}

impl TabGroup {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id, "name": self.name, "color": self.color, "collapsed": self.collapsed,
        })
    }
}

/// A color name that is valid, or the default.
pub fn sanitize_color(c: &str) -> String {
    if COLORS.contains(&c) { c } else { COLORS[0] }.to_string()
}

/// Names are single-line and at most 40 characters.
pub fn sanitize_name(n: &str) -> String {
    n.split(['\n', '\r'])
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(40)
        .collect()
}

/// The first color not used by `groups` (or the least used one).
pub fn next_color(groups: &[TabGroup]) -> String {
    let used = |c: &str| groups.iter().filter(|g| g.color == c).count();
    COLORS
        .iter()
        .min_by_key(|c| used(c))
        .copied()
        .unwrap_or(COLORS[0])
        .to_string()
}

/// Where a tab should move to join `group`: just after the group's last member.
/// `seq` is the group id of every tab in strip order; `from` is the tab's current index.
/// Returns `None` when the group has no members (the tab can stay where it is).
pub fn join_index(seq: &[Option<GroupId>], from: usize, group: GroupId) -> Option<usize> {
    let last = seq
        .iter()
        .enumerate()
        .filter(|&(i, g)| i != from && *g == Some(group))
        .map(|(i, _)| i)
        .max()?;
    // After removing `from`, indices behind it shift left by one.
    Some(if from < last { last } else { last + 1 })
}

/// Whether every group's tabs sit next to each other (`seq`: group of every tab in order).
pub fn all_contiguous(seq: &[Option<GroupId>]) -> bool {
    let mut seen: Vec<GroupId> = Vec::new();
    let mut prev = None;
    for &g in seq {
        if g != prev {
            if let Some(g) = g {
                if seen.contains(&g) {
                    return false;
                }
                seen.push(g);
            }
            prev = g;
        }
    }
    true
}

/// The group a tab belongs to after it was moved to `idx` (seq is already in the new
/// order and `seq[idx]` is the tab's current group). A tab dropped inside another group
/// joins it; a tab dragged away from its own group leaves it.
pub fn group_after_move(seq: &[Option<GroupId>], idx: usize) -> Option<GroupId> {
    let left = idx
        .checked_sub(1)
        .and_then(|i| seq.get(i))
        .copied()
        .flatten();
    let right = seq.get(idx + 1).copied().flatten();
    let own = seq.get(idx).copied().flatten();
    if left.is_some() && left == right {
        return left;
    }
    match own {
        Some(g) if left == Some(g) || right == Some(g) => Some(g),
        _ => None,
    }
}

/// Group ids that have no member tab.
pub fn empty_groups(groups: &[TabGroup], seq: &[Option<GroupId>]) -> Vec<GroupId> {
    groups
        .iter()
        .filter(|g| !seq.contains(&Some(g.id)))
        .map(|g| g.id)
        .collect()
}

/// The tab to activate when the group of the active tab collapses: the nearest tab to the
/// right that is visible (not in `group` and not in a collapsed group), else to the left.
pub fn activate_on_collapse(
    seq: &[Option<GroupId>],
    collapsed: &[GroupId],
    active: usize,
    group: GroupId,
) -> Option<usize> {
    let visible =
        |i: usize| seq[i] != Some(group) && seq[i].is_none_or(|g| !collapsed.contains(&g));
    (active + 1..seq.len())
        .find(|&i| visible(i))
        .or_else(|| (0..active.min(seq.len())).rev().find(|&i| visible(i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(id: GroupId, color: &str) -> TabGroup {
        TabGroup {
            id,
            name: String::new(),
            color: color.into(),
            collapsed: false,
        }
    }

    #[test]
    fn join_moves_after_last_member() {
        let seq = [None, Some(1), Some(1), None, None];
        // Tab 4 joins group 1: goes to index 3 (right after the last member at 2).
        assert_eq!(join_index(&seq, 4, 1), Some(3));
        // Tab 0 joins: after removing it the last member is at 1, so it goes to 2.
        assert_eq!(join_index(&seq, 0, 1), Some(2));
        assert_eq!(join_index(&seq, 0, 9), None);
    }

    #[test]
    fn moving_tabs_joins_or_leaves_groups() {
        // Dropped between two members of group 1.
        assert_eq!(group_after_move(&[Some(1), None, Some(1)], 1), Some(1));
        // Still next to its own group.
        assert_eq!(group_after_move(&[Some(2), Some(2), None], 1), Some(2));
        assert_eq!(group_after_move(&[None, Some(2), Some(2)], 1), Some(2));
        // Dragged away from its group.
        assert_eq!(group_after_move(&[Some(2), None, Some(2)], 0), None);
        assert_eq!(group_after_move(&[None, Some(3), None], 1), None);
        // Dropped inside another group: joins it.
        assert_eq!(group_after_move(&[Some(1), Some(2), Some(1)], 1), Some(1));
    }

    #[test]
    fn colors_and_names() {
        assert_eq!(next_color(&[]), "blue");
        assert_eq!(next_color(&[g(1, "blue"), g(2, "red")]), "yellow");
        assert_eq!(sanitize_color("magenta"), "blue");
        assert_eq!(sanitize_color("green"), "green");
        assert_eq!(sanitize_name("  Work\nstuff "), "Work");
        assert_eq!(sanitize_name(&"x".repeat(60)).len(), 40);
    }

    #[test]
    fn empty_groups_and_collapse_target() {
        let groups = [g(1, "blue"), g(2, "red")];
        assert_eq!(empty_groups(&groups, &[Some(1), None]), vec![2]);
        let seq = [None, Some(1), Some(1), Some(2), None];
        assert_eq!(activate_on_collapse(&seq, &[], 1, 1), Some(3));
        assert_eq!(activate_on_collapse(&seq, &[2], 1, 1), Some(4));
        assert_eq!(activate_on_collapse(&[None, Some(1)], &[], 1, 1), Some(0));
        assert_eq!(activate_on_collapse(&[Some(1), Some(1)], &[], 0, 1), None);
    }

    #[test]
    fn groups_in_one_piece() {
        assert!(all_contiguous(&[None, Some(1), Some(1), None, Some(2)]));
        assert!(all_contiguous(&[]));
        assert!(!all_contiguous(&[Some(1), None, Some(1)]));
        assert!(!all_contiguous(&[Some(1), Some(2), Some(1)]));
    }
}
