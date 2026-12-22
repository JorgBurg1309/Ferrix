// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a dragged tab lands in a tab strip: its new index and group. One function decides it,
//! from the strip's layout as measured at that moment: while dragging, the shell sends fresh rects
//! on every pointer move and opens a gap where this says the tab goes (the gap is the drop
//! indicator); at release it sends them once more and the drop is decided from the release
//! position alone.
//!
//! While dragging, the layout is "live": the dragged tab's own box is the open gap, and the other
//! tabs stand where the gap pushed them. The rules below are stable on such a layout: a tab moves
//! the gap past a neighbour once the pointer passes that neighbour's middle, so opening the gap
//! never moves the answer.
//!
//! Hysteresis: a tab joins a group only when the pointer is clearly inside the group's range
//! (more than `EDGE` px from both ends of it), and leaves it only when the pointer is clearly
//! outside. Within `EDGE` px of an edge it keeps the membership it already has. A group's range
//! starts at the middle of its label: the label's first half means "before the group".

use crate::tab_groups::GroupId;
use serde::Deserialize;

/// Dead band (logical px) at each end of a group's range, see the module comment.
pub const EDGE: f64 = 8.0;

/// A rectangle in client coordinates: `[left, top, right, bottom]`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Rect(pub [f64; 4]);

impl Rect {
    fn lo(&self, v: bool) -> f64 {
        if v { self.0[1] } else { self.0[0] }
    }
    fn hi(&self, v: bool) -> f64 {
        if v { self.0[3] } else { self.0[2] }
    }
    fn mid(&self, v: bool) -> f64 {
        f64::midpoint(self.lo(v), self.hi(v))
    }
}

/// A tab's box, as the strip measured it (for the dragged tab: its gap).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct TabBox {
    pub id: u64,
    pub r: Rect,
}

/// A group's label (chip) and its whole tinted track.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct GroupBox {
    pub id: GroupId,
    pub chip: Rect,
    pub track: Rect,
}

/// The strip's layout and the pointer, in client coordinates of the strip's webview.
/// Tabs hidden in a collapsed group have no box.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Layout {
    #[serde(default)]
    pub vertical: bool,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub tabs: Vec<TabBox>,
    #[serde(default)]
    pub groups: Vec<GroupBox>,
    /// A layout measured during a drag, with the gap open (see the module comment).
    #[serde(default)]
    pub live: bool,
    /// With `live`: the group the gap is in now. Inside a group's dead band the tab keeps this
    /// membership (what the strip shows), not the one it had before the drag.
    #[serde(default)]
    pub held: Option<GroupId>,
    /// A whole group is dragged: the two ends of its copy along the strip.
    #[serde(default)]
    pub span: Option<[f64; 2]>,
}

/// One tab of the window's model, in strip order (pinned tabs first).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub id: u64,
    pub group: Option<GroupId>,
    pub pinned: bool,
}

/// The result: the dragged tab's index in the strip once it is dropped (counted without the
/// tab itself, i.e. its final index) and its group there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drop {
    pub index: usize,
    pub group: Option<GroupId>,
}

/// A run of the strip without the dragged tab: an ungrouped tab or a whole group.
enum Unit<'a> {
    Tab {
        at: usize,
        r: Option<Rect>,
    },
    Group {
        id: GroupId,
        at: usize,
        members: Vec<(&'a Slot, Option<Rect>)>,
        gbox: Option<GroupBox>,
    },
}

impl Unit<'_> {
    fn at(&self) -> usize {
        match self {
            Unit::Tab { at, .. } | Unit::Group { at, .. } => *at,
        }
    }
    fn len(&self) -> usize {
        match self {
            Unit::Tab { .. } => 1,
            Unit::Group { members, .. } => members.len(),
        }
    }
}

/// Where `dragged` (pinned or not) lands for the pointer in `layout`. `slots` is the window's
/// tab order; `dragged` may be missing from it (a tab dragged in from another window).
/// `collapsed` lists the collapsed groups.
pub fn drop_zone(
    slots: &[Slot],
    collapsed: &[GroupId],
    dragged: u64,
    pinned: bool,
    layout: &Layout,
) -> Drop {
    let v = layout.vertical;
    let rect_of = |id: u64| layout.tabs.iter().find(|t| t.id == id).map(|t| t.r);
    let own = slots.iter().find(|s| s.id == dragged);
    if pinned {
        return pinned_zone(slots, dragged, layout);
    }
    // The membership kept inside a dead band: what the strip shows during a drag, else the
    // tab's own group.
    let keep = if layout.live {
        layout.held
    } else {
        own.and_then(|s| s.group)
    };
    let p = if v { layout.y } else { layout.x };

    // The unpinned part of the strip without the dragged tab, as units. A group whose only
    // member is the dragged tab stays a (memberless) unit where the tab was, so it can be kept.
    let mut units: Vec<Unit> = Vec::new();
    let mut at = 0;
    for s in slots {
        if s.pinned {
            if s.id != dragged {
                at += 1;
            }
            continue;
        }
        match s.group {
            Some(g) => {
                let same = matches!(units.last(), Some(Unit::Group { id, .. }) if *id == g);
                if !same {
                    let gbox = layout.groups.iter().find(|b| b.id == g).copied();
                    units.push(Unit::Group {
                        id: g,
                        at,
                        members: Vec::new(),
                        gbox,
                    });
                }
                if s.id != dragged
                    && let Some(Unit::Group { members, .. }) = units.last_mut()
                {
                    members.push((s, rect_of(s.id)));
                    at += 1;
                }
            }
            None if s.id == dragged => {}
            None => {
                units.push(Unit::Tab {
                    at,
                    r: rect_of(s.id),
                });
                at += 1;
            }
        }
    }
    let total = at;
    let pins = slots.iter().filter(|s| s.pinned && s.id != dragged).count();

    // 1. Membership: the group whose range holds the pointer clearly, or whose dead band holds
    //    it while the tab is already in that group.
    let target = units.iter().find(|u| {
        let Unit::Group {
            id, gbox: Some(b), ..
        } = u
        else {
            return false;
        };
        let (a, z) = (b.chip.mid(v), b.track.hi(v));
        let inside = p > a + EDGE && p < z - EDGE;
        let band = (p >= a - EDGE && p <= a + EDGE) || (p >= z - EDGE && p <= z + EDGE);
        inside || (band && keep == Some(*id))
    });
    if let Some(Unit::Group {
        id, at, members, ..
    }) = target
    {
        let shut = collapsed.contains(id);
        let k = if shut {
            members.len()
        } else {
            members
                .iter()
                .filter(|(_, r)| r.is_some_and(|r| p > r.mid(v)))
                .count()
        };
        return Drop {
            index: at + k,
            group: Some(*id),
        };
    }

    // 2. No group: the first unit that lies after the pointer. A tab lies after it once the
    //    pointer is short of its middle; a group, short of the middle of its range (inside the
    //    range the tab would have joined it, so this only splits its two dead bands).
    let after = |u: &Unit| match u {
        Unit::Tab { r: Some(r), .. } => p <= r.mid(v),
        Unit::Tab { r: None, .. } => false,
        Unit::Group { gbox: Some(b), .. } => p <= f64::midpoint(b.chip.mid(v), b.track.hi(v)),
        Unit::Group {
            gbox: None,
            members,
            ..
        } => members
            .iter()
            .find_map(|(_, r)| *r)
            .is_some_and(|r| p <= r.mid(v)),
    };
    // Memberless units (the dragged tab's own group, about to go) take no room in the order.
    let real = |u: &&Unit| u.len() > 0;
    let next = units.iter().filter(real).find(|u| after(u));
    let index = next.map_or(total, Unit::at).max(pins);
    Drop { index, group: None }
}

/// Where a dragged group lands: the index of its first tab, counted without the group's tabs.
/// A group goes between tabs and other groups, never into a group or before a pinned tab.
///
/// A neighbour makes way once the end of the copy that moves towards it passes its middle (a
/// group is held at its label, so the pointer itself would have to go much further). In a
/// `live` layout the group's own track is the gap; from another window there is none.
pub fn group_zone(slots: &[Slot], group: GroupId, layout: &Layout) -> Drop {
    let v = layout.vertical;
    let track = |id| layout.groups.iter().find(|g| g.id == id).map(|g| g.track);
    let gap = track(group).map(|r| r.mid(v));
    let p = if v { layout.y } else { layout.x };
    let [lo, hi] = layout.span.unwrap_or([p, p]);
    let rest = || slots.iter().filter(|s| s.group != Some(group));
    let index = rest()
        .take_while(|s| {
            let r = match s.group {
                Some(g) => track(g),
                None => layout.tabs.iter().find(|t| t.id == s.id).map(|t| t.r),
            };
            let Some(mid) = r.filter(|_| !s.pinned).map(|r| r.mid(v)) else {
                return true;
            };
            if gap.is_some_and(|g| mid > g) {
                hi > mid
            } else {
                lo >= mid
            }
        })
        .count();
    Drop { index, group: None }
}

/// Pinned tabs move among the pinned ones: in reading order, a pin lies before the pointer
/// once the pointer is past its middle (on its row, or on a later row of the sidebar grid).
fn pinned_zone(slots: &[Slot], dragged: u64, l: &Layout) -> Drop {
    let pins: Vec<Rect> = slots
        .iter()
        .filter(|s| s.pinned && s.id != dragged)
        .filter_map(|s| l.tabs.iter().find(|t| t.id == s.id).map(|t| t.r))
        .collect();
    let before = |r: &Rect| {
        if l.vertical {
            l.y > r.0[3] || (l.y >= r.0[1] && l.x > r.mid(false))
        } else {
            l.x > r.mid(false)
        }
    };
    let index = pins.iter().filter(|r| before(r)).count();
    Drop { index, group: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab_groups::drop_group;

    /// A strip item for `strip`: a tab, a pinned tab, or a group (collapsed or not).
    enum It {
        T(u64),
        P(u64),
        G(GroupId, bool, Vec<u64>),
    }
    use It::*;

    const TAB: f64 = 100.0;
    const CHIP: f64 = 60.0;

    /// Lay `items` out like the shelf (or the sidebar when `v`): tabs 100 px with 4 px gaps,
    /// a group's track = 3 px padding, a 60 px label, its tabs 2 px apart, 3 px padding.
    fn strip(items: &[It], v: bool) -> (Vec<Slot>, Vec<GroupId>, Layout) {
        strip_with(items, v, None)
    }

    /// `strip`, where tab `gap` (the dragged tab's gap) is laid out even in a collapsed group,
    /// as the shell shows it.
    fn strip_with(items: &[It], v: bool, gap: Option<u64>) -> (Vec<Slot>, Vec<GroupId>, Layout) {
        let (mut slots, mut shut, mut tabs, mut groups) = (vec![], vec![], vec![], vec![]);
        let mut a = 0.0;
        let rect = |a: f64, len: f64| {
            if v {
                Rect([0.0, a, 200.0, a + len])
            } else {
                Rect([a, 0.0, a + len, 28.0])
            }
        };
        for it in items {
            match it {
                T(id) | P(id) => {
                    slots.push(Slot {
                        id: *id,
                        group: None,
                        pinned: matches!(it, P(_)),
                    });
                    tabs.push(TabBox {
                        id: *id,
                        r: rect(a, TAB),
                    });
                    a += TAB + 4.0;
                }
                G(g, closed, ids) => {
                    let start = a;
                    let chip = rect(a + 3.0, CHIP);
                    a += 3.0 + CHIP;
                    for id in ids {
                        slots.push(Slot {
                            id: *id,
                            group: Some(*g),
                            pinned: false,
                        });
                        if !closed || gap == Some(*id) {
                            a += 2.0;
                            tabs.push(TabBox {
                                id: *id,
                                r: rect(a, TAB),
                            });
                            a += TAB;
                        }
                    }
                    a += 3.0;
                    groups.push(GroupBox {
                        id: *g,
                        chip,
                        track: rect(start, a - start),
                    });
                    if *closed {
                        shut.push(*g);
                    }
                    a += 4.0;
                }
            }
        }
        (
            slots,
            shut,
            Layout {
                vertical: v,
                x: 0.0,
                y: 0.0,
                tabs,
                groups,
                live: false,
                held: None,
                span: None,
            },
        )
    }

    /// The live layout of a drag: `model` (as `strip` items) with `dragged` taken out and put at
    /// `d` (its gap), measured like the strip. Returns the slots of the model (the order Rust
    /// keeps during a drag) with the live rects.
    fn live(model: &[It], dragged: u64, d: Drop, v: bool) -> (Vec<Slot>, Vec<GroupId>, Layout) {
        let (slots, shut, _) = strip(model, v);
        let pinned = slots.iter().any(|s| s.id == dragged && s.pinned);
        // The model without the dragged tab; a group it leaves empty keeps its place.
        let mut items: Vec<It> = model
            .iter()
            .filter(|i| !matches!(i, T(id) | P(id) if *id == dragged))
            .map(|i| match i {
                T(id) => T(*id),
                P(id) => P(*id),
                G(g, c, ids) => G(
                    *g,
                    *c,
                    ids.iter().copied().filter(|x| *x != dragged).collect(),
                ),
            })
            .collect();
        let size = |i: &It| match i {
            G(_, _, ids) => ids.len(),
            _ => 1,
        };
        // Insert it as the shell does: into the group's tabs, else before the item holding the
        // tab at `d.index` (at the end when there is none).
        let mut acc = 0;
        let mut put = None;
        for (k, it) in items.iter().enumerate() {
            if let (Some(g), G(h, _, ids)) = (d.group, it)
                && g == *h
            {
                put = Some((k, Some(d.index.saturating_sub(acc).min(ids.len()))));
                break;
            }
            if d.group.is_none() && size(it) > 0 && acc + size(it) > d.index {
                put = Some((k, None));
                break;
            }
            acc += size(it);
        }
        match put {
            Some((k, Some(at))) => {
                if let G(_, _, ids) = &mut items[k] {
                    ids.insert(at, dragged);
                }
            }
            Some((k, None)) => items.insert(k, if pinned { P(dragged) } else { T(dragged) }),
            None => items.push(if pinned { P(dragged) } else { T(dragged) }),
        }
        let (_, _, mut l) = strip_with(&items, v, Some(dragged));
        l.live = true;
        l.held = d.group;
        (slots, shut, l)
    }

    /// Drop `dragged` with the pointer at `p` along the strip: (index, group).
    fn at(s: &(Vec<Slot>, Vec<GroupId>, Layout), dragged: u64, p: f64) -> (usize, Option<GroupId>) {
        let mut l = s.2.clone();
        if l.vertical {
            (l.x, l.y) = (50.0, p);
        } else {
            (l.x, l.y) = (p, 14.0);
        }
        let pinned = s.0.iter().any(|t| t.id == dragged && t.pinned);
        let d = drop_zone(&s.0, &s.1, dragged, pinned, &l);
        (d.index, d.group)
    }

    fn track(s: &(Vec<Slot>, Vec<GroupId>, Layout), g: GroupId) -> (f64, f64) {
        let b = s.2.groups.iter().find(|b| b.id == g).unwrap();
        let v = s.2.vertical;
        (b.chip.mid(v), b.track.hi(v))
    }

    #[test]
    fn reorder_swaps_at_the_middle_of_the_next_tab() {
        let s = strip(&[T(1), T(2), T(3)], false);
        // Tab 2 spans 104..204 (middle 154); tab 3 spans 208..308 (middle 258).
        assert_eq!(at(&s, 1, 120.0), (0, None));
        assert_eq!(at(&s, 1, 154.0), (0, None));
        assert_eq!(at(&s, 1, 155.0), (1, None));
        assert_eq!(at(&s, 1, 259.0), (2, None));
        assert_eq!(at(&s, 3, 10.0), (0, None));
        assert_eq!(at(&s, 3, 153.0), (1, None));
    }

    #[test]
    fn first_and_last_position() {
        let s = strip(&[T(1), T(2), G(7, false, vec![3, 4]), T(5)], false);
        assert_eq!(at(&s, 5, -50.0), (0, None));
        assert_eq!(at(&s, 1, 5000.0), (4, None));
        assert_eq!(at(&s, 5, 5000.0), (4, None));
        // Pinned tabs stay in front: an unpinned tab dropped over them goes right after them.
        let s = strip(&[P(1), P(2), T(3), T(4)], false);
        assert_eq!(at(&s, 4, 10.0), (2, None));
    }

    #[test]
    fn joins_a_group_only_clearly_inside_it() {
        let s = strip(&[T(1), G(7, false, vec![2, 3]), T(4)], false);
        let (a, z) = track(&s, 7);
        // Over the label's first half (and the dead band around its middle): before the group.
        assert_eq!(at(&s, 1, a - EDGE - 1.0), (0, None));
        assert_eq!(at(&s, 1, a), (0, None));
        assert_eq!(at(&s, 1, a + EDGE), (0, None));
        // Clearly inside: in the group, at its start, then after the members passed.
        assert_eq!(at(&s, 1, a + EDGE + 0.5), (0, Some(7)));
        let r2 = s.2.tabs.iter().find(|t| t.id == 2).unwrap().r;
        assert_eq!(at(&s, 1, r2.mid(false) + 1.0), (1, Some(7)));
        assert_eq!(at(&s, 1, z - EDGE - 0.5), (2, Some(7)));
        // The end's dead band and beyond: after the group, not in it.
        assert_eq!(at(&s, 1, z - EDGE), (2, None));
        assert_eq!(at(&s, 1, z), (2, None));
        assert_eq!(at(&s, 1, z + EDGE + 0.5), (2, None));
        // From the right: the same.
        assert_eq!(at(&s, 4, z), (3, None));
        assert_eq!(at(&s, 4, z - EDGE - 0.5), (3, Some(7)));
    }

    #[test]
    fn leaves_a_group_only_clearly_outside_it() {
        let s = strip(&[T(1), G(7, false, vec![2, 3]), T(4)], false);
        let (a, z) = track(&s, 7);
        // Tab 3 (the last member) at the group's end: stays in it within the dead band.
        assert_eq!(at(&s, 3, z), (2, Some(7)));
        assert_eq!(at(&s, 3, z + EDGE), (2, Some(7)));
        assert_eq!(at(&s, 3, z + EDGE + 0.5), (2, None));
        // Tab 2 (the first member) at the label: stays within the band, leaves before it.
        assert_eq!(at(&s, 2, a - EDGE), (1, Some(7)));
        assert_eq!(at(&s, 2, a), (1, Some(7)));
        assert_eq!(at(&s, 2, a - EDGE - 0.5), (1, None));
        // Far away: out, wherever the pointer is.
        assert_eq!(at(&s, 2, 5000.0), (3, None));
        assert_eq!(at(&s, 2, -50.0), (0, None));
    }

    #[test]
    fn between_two_groups() {
        let s = strip(
            &[G(7, false, vec![1, 2]), G(8, false, vec![3, 4]), T(5)],
            false,
        );
        let (_, z7) = track(&s, 7);
        let (a8, _) = track(&s, 8);
        // In the gap between the tracks and over the second label's first half: between them.
        for p in [z7, z7 + 2.0, z7 + EDGE + 1.0, a8 - EDGE - 1.0, a8] {
            assert_eq!(at(&s, 5, p), (2, None), "p={p}");
        }
        // A member of the first group stays at its end there, until clearly outside.
        assert_eq!(at(&s, 2, z7 + EDGE), (1, Some(7)));
        assert_eq!(at(&s, 2, z7 + EDGE + 1.0), (1, None));
        // ...and joins the second group clearly inside it.
        assert_eq!(at(&s, 2, a8 + EDGE + 1.0), (1, Some(8)));
    }

    #[test]
    fn collapsed_groups() {
        let s = strip(&[T(1), G(7, true, vec![2, 3]), T(4)], false);
        let (a, z) = track(&s, 7);
        assert_eq!(at(&s, 1, a - EDGE - 1.0), (0, None));
        // Over the label's second half: into the group, after its hidden members.
        assert_eq!(at(&s, 1, a + EDGE + 1.0), (2, Some(7)));
        assert_eq!(at(&s, 1, z - EDGE - 1.0), (2, Some(7)));
        assert_eq!(at(&s, 1, z + EDGE + 1.0), (2, None));
        assert_eq!(at(&s, 4, a - EDGE - 1.0), (1, None));
        assert_eq!(at(&s, 4, z + EDGE + 1.0), (3, None));
    }

    #[test]
    fn a_groups_only_tab_can_stay_or_leave() {
        let s = strip(&[T(1), G(7, false, vec![2]), T(3)], false);
        let (a, z) = track(&s, 7);
        assert_eq!(at(&s, 2, f64::midpoint(a, z)), (1, Some(7)));
        assert_eq!(at(&s, 2, z + EDGE), (1, Some(7)));
        assert_eq!(at(&s, 2, z + 20.0), (1, None));
        assert_eq!(at(&s, 2, 5000.0), (2, None));
    }

    #[test]
    fn pinned_tabs_move_among_the_pinned() {
        let s = strip(&[P(1), P(2), P(3), T(4)], false);
        assert_eq!(at(&s, 1, 160.0), (1, None));
        assert_eq!(at(&s, 1, 5000.0), (2, None));
        assert_eq!(at(&s, 3, -10.0), (0, None));
        // The sidebar's grid: rows count first, then the column.
        let mut s = strip(&[P(1), P(2), P(3)], false);
        s.2.vertical = true;
        s.2.tabs[2].r = Rect([0.0, 40.0, 100.0, 70.0]); // pin 3 on a second row
        let mut l = s.2.clone();
        (l.x, l.y) = (10.0, 50.0);
        assert_eq!(drop_zone(&s.0, &[], 1, true, &l).index, 1);
        (l.x, l.y) = (90.0, 50.0);
        assert_eq!(drop_zone(&s.0, &[], 1, true, &l).index, 2);
    }

    #[test]
    fn vertical_tabs_use_the_y_axis() {
        let s = strip(&[T(1), G(7, false, vec![2, 3]), T(4)], true);
        let (a, z) = track(&s, 7);
        assert_eq!(at(&s, 1, a - EDGE - 1.0), (0, None));
        assert_eq!(at(&s, 1, a + EDGE + 1.0), (0, Some(7)));
        assert_eq!(at(&s, 3, z + EDGE + 1.0), (2, None));
        assert_eq!(at(&s, 4, 5000.0), (3, None));
    }

    #[test]
    fn a_tab_from_another_window() {
        let s = strip(&[T(1), G(7, false, vec![2, 3])], false);
        let (a, z) = track(&s, 7);
        assert_eq!(at(&s, 99, -10.0), (0, None));
        assert_eq!(at(&s, 99, a + EDGE + 1.0), (1, Some(7)));
        assert_eq!(at(&s, 99, z), (3, None));
    }

    /// A drag sweeps the pointer across the whole strip and back. At every step the gap opens
    /// where the zone says; measured again with the gap open, the answer settles (it may take a
    /// second step next to the empty label of a group the dragged tab was alone in) and never
    /// swings back to where it just was (no flicker).
    #[test]
    fn the_live_gap_is_stable() {
        for v in [false, true] {
            let model = [
                T(1),
                G(7, false, vec![2, 3]),
                T(4),
                G(8, false, vec![5]),
                T(6),
                G(9, true, vec![10]),
            ];
            for dragged in [1u64, 2, 3, 4, 5, 6] {
                let (slots0, shut0, l0) = strip(&model, v);
                let mut d = drop_zone(&slots0, &shut0, dragged, false, &{
                    let mut l = l0.clone();
                    l.live = true;
                    l.held = slots0.iter().find(|s| s.id == dragged).unwrap().group;
                    let r = l.tabs.iter().find(|t| t.id == dragged).unwrap().r;
                    (l.x, l.y) = if v {
                        (50.0, r.mid(true))
                    } else {
                        (r.mid(false), 14.0)
                    };
                    l
                });
                let path: Vec<f64> = (-20..=1200)
                    .step_by(3)
                    .map(f64::from)
                    .chain((-20..=1200).rev().step_by(3).map(f64::from))
                    .collect();
                for p in path {
                    let (slots, shut, mut l) = live(&model, dragged, d, v);
                    (l.x, l.y) = if v { (50.0, p) } else { (p, 14.0) };
                    let next = drop_zone(&slots, &shut, dragged, false, &l);
                    if next != d {
                        // The gap moves; measured again with the gap in its new place, it settles
                        // within a few steps and never goes back to a place it just left.
                        let mut seen = vec![d, next];
                        let mut cur = next;
                        for _ in 0..3 {
                            let (slots2, shut2, mut l2) = live(&model, dragged, cur, v);
                            (l2.x, l2.y) = (l.x, l.y);
                            let again = drop_zone(&slots2, &shut2, dragged, false, &l2);
                            if again == cur {
                                break;
                            }
                            assert!(
                                !seen.contains(&again),
                                "flicker: tab {dragged} p={p} v={v} {seen:?} -> {again:?}"
                            );
                            seen.push(again);
                            cur = again;
                        }
                        let (slots3, shut3, mut l3) = live(&model, dragged, cur, v);
                        (l3.x, l3.y) = (l.x, l.y);
                        assert_eq!(
                            drop_zone(&slots3, &shut3, dragged, false, &l3),
                            cur,
                            "unsettled: tab {dragged} p={p} v={v} {seen:?}"
                        );
                        d = cur;
                    }
                }
            }
        }
    }

    /// A dragged group goes past a neighbour when the end of its copy passes the neighbour's
    /// middle, stays there once the gap is open, and never lands in a group or before a pin.
    #[test]
    fn group_lands_between_units() {
        // P(9) 0-100, G7 104-..., with G7 the dragged group's gap.
        let lay = |order: &[u8], v| {
            let mut items = vec![P(9)];
            for o in order {
                items.push(match o {
                    7 => G(7, false, vec![2, 3]),
                    8 => G(8, true, vec![4, 5, 6]),
                    _ => T(u64::from(*o)),
                });
            }
            strip(&items, v)
        };
        for v in [false, true] {
            let (slots, _, l) = lay(&[1, 7, 8, 10], v);
            let track = |l: &Layout, g| l.groups.iter().find(|b| b.id == g).unwrap().track;
            let at = |l: &Layout, slots: &[Slot], d: f64| {
                let r = track(l, 7);
                let mut l = l.clone();
                l.span = Some([r.lo(v) + d, r.hi(v) + d]);
                group_zone(slots, 7, &l).index
            };
            let home = track(&l, 7);
            assert_eq!(at(&l, &slots, 0.0), 2, "at rest it stays");
            let over8 = track(&l, 8).mid(v) - home.hi(v);
            assert_eq!(at(&l, &slots, over8 - 1.0), 2);
            assert_eq!(at(&l, &slots, over8 + 1.0), 5, "past the whole folded group");
            // The gap now stands after group 8; the copy is where it was: nothing changes.
            let (slots2, _, l2) = lay(&[1, 8, 7, 10], v);
            let shift = home.lo(v) - track(&l2, 7).lo(v);
            assert_eq!(at(&l2, &slots2, shift + over8 + 1.0), 5, "stable");
            assert_eq!(at(&l, &slots, 5000.0), 6, "the far end");
            assert_eq!(at(&l, &slots, -5000.0), 1, "after the pinned tab");
            // From another window: by the pointer, no gap in the strip.
            let mut other = lay(&[1, 8, 10], v);
            for (p, want) in [(-50.0, 1), (170.0, 2), (5000.0, 6)] {
                (other.2.x, other.2.y) = (p, p);
                assert_eq!(group_zone(&other.0, 7, &other.2).index, want, "p={p}");
            }
        }
    }

    /// Every pointer position, for every tab of a strip with groups next to each other and a
    /// collapsed one: the result is one `drop_group` agrees with, so it never splits a group.
    #[test]
    fn no_position_splits_a_group() {
        for v in [false, true] {
            let s = strip(
                &[
                    P(9),
                    T(1),
                    G(7, false, vec![2, 3]),
                    G(8, false, vec![4]),
                    T(5),
                    G(6, true, vec![10, 11]),
                ],
                v,
            );
            for d in s.0.iter().filter(|t| !t.pinned) {
                let mut seq: Vec<Option<GroupId>> = s.0.iter().map(|t| t.group).collect();
                seq.remove(s.0.iter().position(|t| t.id == d.id).unwrap());
                let mut p = -40.0;
                while p < 1100.0 {
                    let (i, g) = at(&s, d.id, p);
                    assert!(i >= 1, "before the pinned tab: tab {} p={p}", d.id);
                    let sole = g.is_some() && g == d.group && !seq.contains(&g);
                    assert!(
                        sole || drop_group(&seq, i, g) == g,
                        "tab {} p={p} -> {i} {g:?}",
                        d.id
                    );
                    p += 0.5;
                }
            }
        }
    }
}
