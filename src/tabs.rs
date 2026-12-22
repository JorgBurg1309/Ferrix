// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure tab-strip ordering logic, independent of webviews so it can be unit tested.

/// An ordered list of tabs with one active tab.
#[derive(Debug, Clone)]
pub struct TabStrip<T> {
    items: Vec<T>,
    active: usize,
}

impl<T> Default for TabStrip<T> {
    fn default() -> Self {
        TabStrip {
            items: Vec::new(),
            active: 0,
        }
    }
}

impl<T> TabStrip<T> {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> Option<&T> {
        self.items.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut T> {
        self.items.get_mut(self.active)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }

    pub fn get(&self, i: usize) -> Option<&T> {
        self.items.get(i)
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.items.get_mut(i)
    }

    pub fn position(&self, pred: impl Fn(&T) -> bool) -> Option<usize> {
        self.items.iter().position(pred)
    }

    pub fn find_mut(&mut self, pred: impl Fn(&T) -> bool) -> Option<&mut T> {
        self.items.iter_mut().find(|t| pred(t))
    }

    /// Insert at `index` (clamped). Does not change which tab is active,
    /// except that the active index shifts to keep pointing at the same tab.
    pub fn insert(&mut self, index: usize, item: T) -> usize {
        let index = index.min(self.items.len());
        let was_empty = self.items.is_empty();
        self.items.insert(index, item);
        if !was_empty && index <= self.active {
            self.active += 1;
        }
        index
    }

    #[cfg(test)]
    pub fn push(&mut self, item: T) -> usize {
        let n = self.items.len();
        self.insert(n, item)
    }

    /// Activate index `i` (ignored if out of range). Returns true if it changed.
    pub fn activate(&mut self, i: usize) -> bool {
        if i < self.items.len() && i != self.active {
            self.active = i;
            true
        } else {
            false
        }
    }

    /// Remove the tab at `i`. If it was active, the tab to its right (or the
    /// last tab, if it was rightmost) becomes active, like Chrome.
    pub fn remove(&mut self, i: usize) -> Option<T> {
        if i >= self.items.len() {
            return None;
        }
        let item = self.items.remove(i);
        if self.items.is_empty() {
            self.active = 0;
        } else if i < self.active || self.active >= self.items.len() {
            self.active -= 1;
        }
        Some(item)
    }

    /// Move the tab at `from` to position `to` (clamped), keeping the same tab active.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() {
            return false;
        }
        let to = to.min(self.items.len() - 1);
        if from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        let a = self.active;
        self.active = if a == from {
            to
        } else if from < a && to >= a {
            a - 1
        } else if from > a && to <= a {
            a + 1
        } else {
            a
        };
        true
    }

    /// Move the `n` tabs from `from` on together: the first one goes to `to`, counted without
    /// them. The same tab stays active.
    pub fn move_run(&mut self, from: usize, n: usize, to: usize) {
        for k in 0..n {
            if to <= from {
                self.move_tab(from + k, to + k);
            } else {
                self.move_tab(from, to + n - 1);
            }
        }
    }

    /// Index of next tab (wrapping), for Ctrl+Tab. `forward=false` for Ctrl+Shift+Tab.
    pub fn cycle_index(&self, forward: bool) -> usize {
        let n = self.items.len();
        if n == 0 {
            return 0;
        }
        if forward {
            (self.active + 1) % n
        } else {
            (self.active + n - 1) % n
        }
    }

    /// Ctrl+1..8 select that tab; Ctrl+9 selects the last tab.
    pub fn number_shortcut_index(&self, n: usize) -> Option<usize> {
        if self.items.is_empty() || n == 0 {
            return None;
        }
        if n == 9 {
            return Some(self.items.len() - 1);
        }
        (n - 1 < self.items.len()).then_some(n - 1)
    }
}

/// Where a tab may go when moved to `to`: pinned tabs stay within the leading pinned
/// section (`pinned` tabs, including this one if it is pinned), others after it.
pub fn clamp_to_section(to: usize, pinned: usize, len: usize, is_pinned: bool) -> usize {
    if is_pinned {
        to.min(pinned.saturating_sub(1))
    } else {
        to.clamp(pinned.min(len.saturating_sub(1)), len.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_sections() {
        // 2 pinned of 5
        assert_eq!(clamp_to_section(4, 2, 5, true), 1);
        assert_eq!(clamp_to_section(0, 2, 5, true), 0);
        assert_eq!(clamp_to_section(0, 2, 5, false), 2);
        assert_eq!(clamp_to_section(9, 2, 5, false), 4);
        assert_eq!(clamp_to_section(3, 0, 5, false), 3);
        // all pinned
        assert_eq!(clamp_to_section(0, 3, 3, false), 2);
    }

    fn strip(n: usize) -> TabStrip<usize> {
        let mut s = TabStrip::default();
        for i in 0..n {
            s.push(i);
        }
        s
    }

    fn order(s: &TabStrip<usize>) -> Vec<usize> {
        s.iter().copied().collect()
    }

    #[test]
    fn push_keeps_first_active() {
        let s = strip(3);
        assert_eq!(s.active_index(), 0);
        assert_eq!(s.active(), Some(&0));
    }

    #[test]
    fn insert_before_active_shifts_active() {
        let mut s = strip(3);
        s.activate(1);
        s.insert(0, 9);
        assert_eq!(s.active(), Some(&1));
        s.insert(3, 8);
        assert_eq!(s.active(), Some(&1));
    }

    #[test]
    fn close_active_selects_right_neighbor() {
        let mut s = strip(4);
        s.activate(1);
        s.remove(1);
        assert_eq!(s.active(), Some(&2));
    }

    #[test]
    fn close_last_active_selects_left() {
        let mut s = strip(3);
        s.activate(2);
        s.remove(2);
        assert_eq!(s.active(), Some(&1));
    }

    #[test]
    fn close_before_active_keeps_active_tab() {
        let mut s = strip(4);
        s.activate(2);
        s.remove(0);
        assert_eq!(s.active(), Some(&2));
        s.remove(2);
        assert_eq!(s.active(), Some(&2));
        assert_eq!(order(&s), vec![1, 2]);
    }

    #[test]
    fn close_everything() {
        let mut s = strip(2);
        s.remove(0);
        s.remove(0);
        assert!(s.is_empty());
        assert_eq!(s.active(), None);
        assert!(s.remove(0).is_none());
    }

    #[test]
    fn move_keeps_active_tab() {
        let mut s = strip(5);
        s.activate(2);
        assert!(s.move_tab(0, 4));
        assert_eq!(order(&s), vec![1, 2, 3, 4, 0]);
        assert_eq!(s.active(), Some(&2));
        assert!(s.move_tab(4, 0));
        assert_eq!(order(&s), vec![0, 1, 2, 3, 4]);
        assert_eq!(s.active(), Some(&2));
        assert!(s.move_tab(2, 0));
        assert_eq!(s.active(), Some(&2));
        assert_eq!(s.active_index(), 0);
        assert!(!s.move_tab(1, 1));
        assert!(!s.move_tab(9, 1));
        assert!(s.move_tab(0, 99));
        assert_eq!(order(&s), vec![0, 1, 3, 4, 2]);
    }

    #[test]
    fn move_run_keeps_order_and_active_tab() {
        for from in 0..5 {
            for to in 0..=4 {
                for active in 0..6 {
                    let mut s = strip(6);
                    s.activate(active);
                    let mut want = order(&s);
                    let run: Vec<_> = want.drain(from..from + 2).collect();
                    want.splice(to..to, run);
                    let was = *s.active().unwrap();
                    s.move_run(from, 2, to);
                    assert_eq!(order(&s), want, "from {from} to {to}");
                    assert_eq!(*s.active().unwrap(), was);
                }
            }
        }
    }

    #[test]
    fn cycling_wraps() {
        let mut s = strip(3);
        assert_eq!(s.cycle_index(true), 1);
        assert_eq!(s.cycle_index(false), 2);
        s.activate(2);
        assert_eq!(s.cycle_index(true), 0);
    }

    #[test]
    fn number_shortcuts() {
        let s = strip(3);
        assert_eq!(s.number_shortcut_index(1), Some(0));
        assert_eq!(s.number_shortcut_index(3), Some(2));
        assert_eq!(s.number_shortcut_index(4), None);
        assert_eq!(s.number_shortcut_index(9), Some(2));
        assert_eq!(strip(0).number_shortcut_index(9), None);
    }
}
