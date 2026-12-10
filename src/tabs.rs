//! The tabs of a window (ADR 0056): which documents are open side by side,
//! which one is on screen, and the closed ones that can be reopened.
//!
//! Only the list is kept here, without any interface. What a tab holds
//! ([`Tabs`]' `Content`: its history, its side panel…) is up to the editor.
//! There is always at least one tab, and one of them is active.

/// The tabs of one window, from left to right.
///
/// Invariants: `open` is never empty, and `active` is an index of it.
#[derive(Debug)]
pub struct Tabs<Content> {
    /// The open tabs, from left to right.
    open: Vec<Content>,
    /// The position in `open` of the tab on screen.
    active: usize,
    /// The closed tabs with the position they had, the last closed at the
    /// end.
    closed: Vec<(usize, Content)>,
}

impl<Content> Tabs<Content> {
    /// A window with a single tab.
    pub fn new(first: Content) -> Self {
        Self {
            open: vec![first],
            active: 0,
            closed: Vec::new(),
        }
    }

    /// How many tabs are open: at least one.
    pub fn count(&self) -> usize {
        self.open.len()
    }

    /// The position of the tab on screen, 0 for the leftmost.
    pub fn active_index(&self) -> usize {
        self.active
    }

    /// The tab on screen.
    #[cfg(test)]
    pub fn active(&self) -> &Content {
        &self.open[self.active]
    }

    /// The tab on screen, to change it.
    pub fn active_mut(&mut self) -> &mut Content {
        &mut self.open[self.active]
    }

    /// The open tabs, from left to right.
    pub fn iter(&self) -> impl Iterator<Item = &Content> {
        self.open.iter()
    }

    // --- Changing the list ----------------------------------------------------

    /// Whether a closed tab can be reopened.
    pub fn has_closed(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Shows the tab at `index`. Returns `false`, changing nothing, when
    /// there is no such tab.
    pub fn activate(&mut self, index: usize) -> bool {
        if index >= self.open.len() {
            return false;
        }
        self.active = index;
        true
    }

    /// Shows the tab to the right, or the leftmost after the last one.
    pub fn activate_next(&mut self) {
        let next = (self.active + 1) % self.open.len();
        self.activate(next);
    }

    /// Shows the tab to the left, or the rightmost before the first one.
    pub fn activate_previous(&mut self) {
        // One step back round the tabs is `len - 1` steps forward, which
        // never goes below zero.
        let previous = (self.active + self.open.len() - 1) % self.open.len();
        self.activate(previous);
    }

    /// Adds a tab at the right end and shows it.
    pub fn open(&mut self, content: Content) {
        self.open.push(content);
        self.activate(self.open.len() - 1);
    }

    /// Closes the tab at `index`, keeping it to be reopened. The last tab
    /// can't be closed: returns `false` then, or when there is no such tab.
    ///
    /// The same tab stays on screen. When it is the one closed, its right
    /// neighbour takes its place, or its left one if it was the rightmost.
    pub fn close(&mut self, index: usize) -> bool {
        if self.open.len() == 1 || index >= self.open.len() {
            return false;
        }
        let content = self.open.remove(index);
        self.closed.push((index, content));
        // A tab left of the shown one shifts it; closing the rightmost while
        // shown steps back.
        if index < self.active || self.active == self.open.len() {
            self.active -= 1;
        }
        true
    }

    /// Puts the last closed tab back where it was (at the right end if the
    /// list is now shorter) and shows it. Returns `false` when no tab was
    /// closed.
    pub fn reopen(&mut self) -> bool {
        let Some((position, content)) = self.closed.pop() else {
            return false;
        };
        let position = position.min(self.open.len());
        self.open.insert(position, content);
        self.activate(position)
    }

    /// Moves the tab at `from` to the position `to`; the same tab stays on
    /// screen. Returns `false`, changing nothing, when either position is
    /// past the end.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.open.len() || to >= self.open.len() {
            return false;
        }
        let content = self.open.remove(from);
        self.open.insert(to, content);
        // The shown tab keeps being shown wherever it went.
        if self.active == from {
            self.active = to;
        } else if from < self.active && self.active <= to {
            self.active -= 1;
        } else if to <= self.active && self.active < from {
            self.active += 1;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tabs named by `names`, the one at `active` on screen. Built directly,
    /// so each test only needs the function it is about.
    fn tabs(names: &[&'static str], active: usize) -> Tabs<&'static str> {
        Tabs {
            open: names.to_vec(),
            active,
            closed: Vec::new(),
        }
    }

    fn names(tabs: &Tabs<&'static str>) -> Vec<&'static str> {
        tabs.iter().copied().collect()
    }

    #[test]
    fn a_new_window_has_one_tab_on_screen() {
        let tabs = Tabs::new("a");
        assert_eq!((tabs.count(), tabs.active_index()), (1, 0));
        assert_eq!(*tabs.active(), "a");
    }

    #[test]
    fn activate_shows_an_existing_tab_only() {
        let mut tabs = tabs(&["a", "b", "c"], 0);
        assert!(tabs.activate(2));
        assert_eq!(*tabs.active(), "c");
        assert!(!tabs.activate(3));
        assert_eq!(*tabs.active(), "c");
    }

    #[test]
    fn next_and_previous_go_round() {
        let mut tabs = tabs(&["a", "b", "c"], 2);
        tabs.activate_next();
        assert_eq!(*tabs.active(), "a");
        tabs.activate_previous();
        assert_eq!(*tabs.active(), "c");
        tabs.activate_previous();
        assert_eq!(*tabs.active(), "b");
    }

    #[test]
    fn a_new_tab_goes_to_the_right_end_and_is_shown() {
        let mut tabs = tabs(&["a", "b"], 0);
        tabs.open("c");
        assert_eq!(names(&tabs), ["a", "b", "c"]);
        assert_eq!(*tabs.active(), "c");
    }

    #[test]
    fn closing_another_tab_keeps_the_one_on_screen() {
        let mut before = tabs(&["a", "b", "c"], 1);
        assert!(before.close(0));
        assert_eq!((names(&before), *before.active()), (vec!["b", "c"], "b"));
        let mut after = tabs(&["a", "b", "c"], 1);
        assert!(after.close(2));
        assert_eq!((names(&after), *after.active()), (vec!["a", "b"], "b"));
    }

    #[test]
    fn closing_the_shown_tab_shows_a_neighbour() {
        let mut middle = tabs(&["a", "b", "c"], 1);
        middle.close(1);
        assert_eq!(*middle.active(), "c");
        let mut rightmost = tabs(&["a", "b", "c"], 2);
        rightmost.close(2);
        assert_eq!(*rightmost.active(), "b");
    }

    #[test]
    fn the_last_tab_stays() {
        let mut tabs = tabs(&["a"], 0);
        assert!(!tabs.close(0));
        assert!(!tabs.close(5));
        assert_eq!(names(&tabs), ["a"]);
    }

    #[test]
    fn reopening_puts_tabs_back_where_they_were() {
        let mut tabs = tabs(&["a", "b", "c"], 0);
        assert!(!tabs.reopen(), "nothing was closed");
        tabs.close(1);
        tabs.close(1);
        assert!(tabs.reopen());
        assert_eq!((names(&tabs), *tabs.active()), (vec!["a", "c"], "c"));
        assert!(tabs.reopen());
        assert_eq!((names(&tabs), *tabs.active()), (vec!["a", "b", "c"], "b"));
    }

    #[test]
    fn a_moved_tab_leaves_the_same_one_on_screen() {
        let mut tabs = tabs(&["a", "b", "c"], 1);
        assert!(tabs.move_tab(0, 2));
        assert_eq!((names(&tabs), *tabs.active()), (vec!["b", "c", "a"], "b"));
        assert!(tabs.move_tab(0, 1));
        assert_eq!((names(&tabs), *tabs.active()), (vec!["c", "b", "a"], "b"));
        assert!(!tabs.move_tab(0, 3));
        assert!(!tabs.move_tab(3, 0));
    }

    /// Many operations in a row, in a fixed but mixed order: there is
    /// always a tab on screen, and no tab is lost.
    #[test]
    fn the_invariants_hold_whatever_is_done() {
        let mut tabs = Tabs::new(0_usize);
        let mut created = 1;
        for step in 0..2_000_usize {
            let target = (step * 7) % 11;
            match (step * 13 + step / 5) % 7 {
                0 => {
                    tabs.open(created);
                    created += 1;
                }
                1 => {
                    tabs.close(target);
                }
                2 => {
                    tabs.reopen();
                }
                3 => {
                    tabs.move_tab(target, (step * 3) % 11);
                }
                4 => {
                    tabs.activate(target);
                }
                5 => tabs.activate_next(),
                _ => tabs.activate_previous(),
            }
            assert!(tabs.active < tabs.open.len(), "step {step}");
            assert_eq!(tabs.open.len() + tabs.closed.len(), created, "step {step}");
        }
    }
}
