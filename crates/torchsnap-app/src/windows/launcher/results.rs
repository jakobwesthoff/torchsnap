// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The result list's state without any GPUI: per-source batches merged
//! into one sorted list, the selection, and the 8-row window over it.
//!
//! Ported from the React launcher as of `548d921b`: `useSearch.ts` (batches),
//! `compareEntries.ts` (order), `Launcher.tsx` (selection kept on a late
//! batch) and `useWindowedList.ts` (window and wheel), all under
//! `src/launcher/`.

use std::cmp::Ordering;
use std::ops::Range;

use crate::ports::launcher::SourcedEntry;

/// Rows shown at once on a roomy screen, and the most a page ever holds:
/// the card's tallest room is this many rows.
pub const PAGE_SIZE: usize = 8;

/// Score DESC, source ASC, id ASC, strings in code point order. The host's
/// `SourcedEntry::cmp_sort_key` sorts the same way.
pub fn compare_entries(a: &SourcedEntry, b: &SourcedEntry) -> Ordering {
    b.score
        .cmp(&a.score)
        .then_with(|| a.source.cmp(&b.source))
        .then_with(|| a.id.cmp(&b.id))
}

// =========================================================
// Merged results
// =========================================================

/// The entries of one search, one batch per result source.
#[derive(Default)]
pub struct ResultSet {
    /// In arrival order; the order does not matter after sorting.
    batches: Vec<(String, Vec<SourcedEntry>)>,
    sorted: Vec<SourcedEntry>,
}

impl ResultSet {
    pub fn entries(&self) -> &[SourcedEntry] {
        &self.sorted
    }

    pub fn len(&self) -> usize {
        self.sorted.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sorted.is_empty()
    }

    pub fn clear(&mut self) {
        self.batches.clear();
        self.sorted.clear();
    }

    /// Replaces the batch of `source`. An empty batch removes the source,
    /// so a gadget that stops matching drops its old rows.
    pub fn apply_batch(&mut self, source: String, entries: Vec<SourcedEntry>) {
        let existing = self.batches.iter().position(|(name, _)| *name == source);
        match (existing, entries.is_empty()) {
            (Some(index), true) => {
                self.batches.remove(index);
            }
            (Some(index), false) => self.batches[index].1 = entries,
            (None, true) => {}
            (None, false) => self.batches.push((source, entries)),
        }
        self.sorted = self
            .batches
            .iter()
            .flat_map(|(_, entries)| entries.iter().cloned())
            .collect();
        self.sorted.sort_by(compare_entries);
    }
}

// =========================================================
// Selection and the visible window
// =========================================================

/// Which row is selected and which rows are visible: [`PAGE_SIZE`] of
/// them, or fewer on a work area too small for all (see
/// [`set_page_size`](Self::set_page_size)). Every method takes the current
/// result count, because the list itself lives in `ResultSet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListState {
    selected: usize,
    window_start: usize,
    page: usize,
}

impl Default for ListState {
    fn default() -> Self {
        Self {
            selected: 0,
            window_start: 0,
            page: PAGE_SIZE,
        }
    }
}

impl ListState {
    /// Rows shown at once. The launcher sets it to the rows its geometry
    /// fits in the card's room (`ResultStops::rows_in`), and the page keys
    /// move by the same room.
    pub fn page_size(&self) -> usize {
        self.page
    }

    /// Shows `rows` rows at once, between 1 and [`PAGE_SIZE`]. The rest of
    /// the list scrolls, and the window moves if the selection fell out. A
    /// page that keeps its size leaves the window where the wheel put it.
    pub fn set_page_size(&mut self, rows: usize, count: usize) {
        let page = rows.clamp(1, PAGE_SIZE);
        if page == self.page {
            self.window_start = self.window_start.min(count.saturating_sub(self.page));
            return;
        }
        self.page = page;
        self.follow(count);
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The indices of the rows to draw.
    pub fn visible(&self, count: usize) -> Range<usize> {
        self.window_start..(self.window_start + self.page).min(count)
    }

    /// Back to the first row, as for a new query.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Selects the first row and shows the list from the top, keeping the
    /// page size.
    pub fn select_first(&mut self) {
        self.selected = 0;
        self.window_start = 0;
    }

    /// Moves the selection by `delta` rows, clamped to the list without
    /// wrapping around (arrow keys move by 1, page keys by a page).
    pub fn move_by(&mut self, delta: isize, count: usize) {
        if count == 0 {
            return;
        }
        let target = self.selected as isize + delta;
        self.selected = target.clamp(0, count as isize - 1) as usize;
        self.follow(count);
    }

    /// Selects `index` directly (mouse hover).
    pub fn select(&mut self, index: usize, count: usize) {
        if index < count {
            self.selected = index;
            self.follow(count);
        }
    }

    /// Shifts the window by one row per wheel event, in the direction of
    /// `delta`, and the selection with it so the highlight keeps its place
    /// on screen. Returns whether anything moved.
    pub fn wheel(&mut self, delta: f32, count: usize) -> bool {
        let step = if delta > 0.0 {
            1
        } else if delta < 0.0 {
            -1
        } else {
            return false;
        };
        let max_start = count.saturating_sub(self.page) as isize;
        let new_start = (self.window_start as isize + step).clamp(0, max_start) as usize;
        if new_start == self.window_start {
            return false;
        }
        let offset = self.selected as isize - self.window_start as isize;
        let new_selected = (new_start as isize + offset).clamp(0, count as isize - 1);
        self.window_start = new_start;
        self.selected = new_selected as usize;
        true
    }

    /// Shifts the window by one row per wheel event and leaves the
    /// selection where it is, for while the selection is not on a row.
    /// Returns whether the window moved.
    pub fn scroll(&mut self, delta: f32, count: usize) -> bool {
        let step = if delta > 0.0 {
            1
        } else if delta < 0.0 {
            -1
        } else {
            return false;
        };
        let max_start = count.saturating_sub(self.page) as isize;
        let new_start = (self.window_start as isize + step).clamp(0, max_start) as usize;
        let moved = new_start != self.window_start;
        self.window_start = new_start;
        moved
    }

    /// Keeps the selection on the same entry after a late batch re-sorted
    /// the list. Only a selection the user moved is kept: at row 0 the
    /// selection stays on whatever ranks first, so a better late match
    /// takes the top.
    pub fn keep_entry_after_merge(
        &mut self,
        previous: Option<&SourcedEntry>,
        entries: &[SourcedEntry],
    ) {
        if self.selected > 0
            && let Some(previous) = previous
            && let Ok(index) = entries.binary_search_by(|probe| compare_entries(probe, previous))
        {
            self.selected = index;
        }
        self.selected = self.selected.min(entries.len().saturating_sub(1));
        self.follow(entries.len());
    }

    /// Moves the window the least needed to show the selection, clamped to
    /// the list.
    fn follow(&mut self, count: usize) {
        if self.selected < self.window_start {
            self.window_start = self.selected;
        } else if self.selected >= self.window_start + self.page {
            self.window_start = self.selected + 1 - self.page;
        }
        self.window_start = self.window_start.min(count.saturating_sub(self.page));
    }
}

// =========================================================
// Hover
// =========================================================

/// What the pointer is over: a row by its index, or the inline view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hovered {
    Row(usize),
    Inline,
}

/// Decides when the pointer moves the selection (`mouseActiveRef` in
/// `ResultList.tsx`, `onMouseEnter` in `ResultRow.tsx`, both under
/// `src/launcher/` at `548d921b`).
///
/// A row selects only when the pointer arrives on it from elsewhere, and
/// only by a move that changed the pointer's position. A key press that
/// moved the selection away from the row under the pointer is therefore
/// not undone by the next tiny move inside that row.
#[derive(Debug, Default)]
pub struct HoverGate {
    under: Option<Hovered>,
    position: Option<(f32, f32)>,
}

impl HoverGate {
    /// Whether a move event over `target` at `position` should select it.
    pub fn follows(&mut self, target: Hovered, position: (f32, f32)) -> bool {
        if self.position.replace(position) == Some(position) {
            return false;
        }
        self.under.replace(target) != Some(target)
    }

    /// Forgets what is under the pointer, for when the rows or the inline
    /// view change: what is there now is new, and the next move may
    /// select it.
    pub fn rows_changed(&mut self) {
        self.under = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: &str, id: &str, score: u32) -> SourcedEntry {
        SourcedEntry {
            source: source.into(),
            id: id.into(),
            title: id.into(),
            subtitle: None,
            icon: None,
            score,
            title_positions: Vec::new(),
            subtitle_positions: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn ids(set: &ResultSet) -> Vec<&str> {
        set.entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect()
    }

    fn filled(count: usize) -> Vec<SourcedEntry> {
        (0..count)
            .map(|index| entry("apps", &format!("{index:02}"), 1000 - index as u32))
            .collect()
    }

    #[test]
    fn sorts_by_score_then_source_then_id() {
        let mut set = ResultSet::default();
        set.apply_batch(
            "catalog".into(),
            vec![
                entry("b", "x", 5),
                entry("a", "y", 5),
                entry("a", "b", 5),
                entry("z", "z", 9),
            ],
        );
        assert_eq!(ids(&set), ["z", "b", "y", "x"]);
    }

    #[test]
    fn code_point_order_puts_uppercase_first() {
        let mut set = ResultSet::default();
        set.apply_batch("s".into(), vec![entry("s", "a", 1), entry("s", "B", 1)]);
        assert_eq!(ids(&set), ["B", "a"]);
    }

    #[test]
    fn a_batch_replaces_its_source_and_keeps_the_others() {
        let mut set = ResultSet::default();
        set.apply_batch("catalog".into(), vec![entry("apps", "safari", 10)]);
        set.apply_batch("calc".into(), vec![entry("calc", "1", 5)]);
        set.apply_batch("calc".into(), vec![entry("calc", "2", 20)]);
        assert_eq!(ids(&set), ["2", "safari"]);
    }

    #[test]
    fn an_empty_batch_evicts_its_source() {
        let mut set = ResultSet::default();
        set.apply_batch("catalog".into(), vec![entry("apps", "safari", 10)]);
        set.apply_batch("calc".into(), vec![entry("calc", "1", 5)]);
        set.apply_batch("calc".into(), Vec::new());
        assert_eq!(ids(&set), ["safari"]);
        set.apply_batch("unknown".into(), Vec::new());
        assert_eq!(set.len(), 1);
        set.clear();
        assert!(set.is_empty());
    }

    #[test]
    fn arrows_clamp_without_wrapping() {
        let mut list = ListState::default();
        list.move_by(-1, 3);
        assert_eq!(list.selected(), 0);
        list.move_by(1, 3);
        list.move_by(1, 3);
        list.move_by(1, 3);
        assert_eq!(list.selected(), 2);
    }

    #[test]
    fn moving_in_an_empty_list_does_nothing() {
        let mut list = ListState::default();
        list.move_by(1, 0);
        assert_eq!(list, ListState::default());
        assert_eq!(list.visible(0), 0..0);
    }

    #[test]
    fn page_keys_jump_eight_rows_and_clamp() {
        let mut list = ListState::default();
        list.move_by(PAGE_SIZE as isize, 20);
        assert_eq!(list.selected(), 8);
        list.move_by(PAGE_SIZE as isize, 20);
        list.move_by(PAGE_SIZE as isize, 20);
        assert_eq!(list.selected(), 19);
        list.move_by(-(PAGE_SIZE as isize), 20);
        assert_eq!(list.selected(), 11);
    }

    #[test]
    fn a_smaller_page_shows_fewer_rows_and_scrolls_the_rest() {
        let mut list = ListState::default();
        list.set_page_size(3, 10);
        assert_eq!(list.visible(10), 0..3);
        list.move_by(3, 10);
        assert_eq!((list.selected(), list.visible(10)), (3, 1..4));
        // A page key moves by the page, not by eight.
        list.move_by(list.page_size() as isize, 10);
        assert_eq!((list.selected(), list.visible(10)), (6, 4..7));
        assert!(list.wheel(1.0, 10));
        assert_eq!(list.visible(10), 5..8);
        assert_eq!(list.selected(), 7);
    }

    #[test]
    fn shrinking_the_page_keeps_the_selection_visible() {
        let mut list = ListState::default();
        list.move_by(7, 20);
        list.set_page_size(4, 20);
        assert_eq!((list.selected(), list.visible(20)), (7, 4..8));
        list.set_page_size(0, 20);
        assert_eq!(list.page_size(), 1);
        assert_eq!(list.visible(20), 7..8);
        list.set_page_size(100, 20);
        assert_eq!(list.page_size(), PAGE_SIZE);
    }

    #[test]
    fn the_window_follows_the_selection_with_minimal_movement() {
        let mut list = ListState::default();
        for _ in 0..7 {
            list.move_by(1, 20);
        }
        assert_eq!((list.selected(), list.window_start), (7, 0));
        list.move_by(1, 20);
        assert_eq!((list.selected(), list.window_start), (8, 1));
        assert_eq!(list.visible(20), 1..9);
        // Moving back up inside the window leaves the window alone.
        list.move_by(-3, 20);
        assert_eq!((list.selected(), list.window_start), (5, 1));
        list.move_by(-5, 20);
        assert_eq!((list.selected(), list.window_start), (0, 0));
    }

    #[test]
    fn the_window_is_short_when_the_list_is() {
        let list = ListState::default();
        assert_eq!(list.visible(3), 0..3);
    }

    #[test]
    fn hover_selects_inside_the_list_only() {
        let mut list = ListState::default();
        list.select(4, 6);
        assert_eq!(list.selected(), 4);
        list.select(6, 6);
        assert_eq!(list.selected(), 4);
    }

    #[test]
    fn the_pointer_selects_a_row_it_arrives_on_once() {
        let mut gate = HoverGate::default();
        assert!(gate.follows(Hovered::Row(2), (10.0, 120.0)));
        // Moving inside the same row leaves a selection made by keys alone.
        assert!(!gate.follows(Hovered::Row(2), (11.0, 121.0)));
        assert!(gate.follows(Hovered::Row(3), (11.0, 180.0)));
    }

    #[test]
    fn an_event_that_does_not_move_the_pointer_selects_nothing() {
        let mut gate = HoverGate::default();
        assert!(gate.follows(Hovered::Row(1), (10.0, 60.0)));
        assert!(!gate.follows(Hovered::Row(2), (10.0, 60.0)));
    }

    #[test]
    fn new_rows_under_the_pointer_can_be_selected_after_a_move() {
        let mut gate = HoverGate::default();
        assert!(gate.follows(Hovered::Row(2), (10.0, 120.0)));
        gate.rows_changed();
        assert!(gate.follows(Hovered::Row(2), (11.0, 121.0)));
    }

    #[test]
    fn the_inline_view_is_a_target_of_its_own() {
        let mut gate = HoverGate::default();
        assert!(gate.follows(Hovered::Inline, (10.0, 20.0)));
        assert!(!gate.follows(Hovered::Inline, (11.0, 21.0)));
        // Row 0 is a different target from the inline view above it.
        assert!(gate.follows(Hovered::Row(0), (11.0, 90.0)));
        assert!(gate.follows(Hovered::Inline, (11.0, 20.0)));
    }

    #[test]
    fn scrolling_moves_the_window_and_leaves_the_selection() {
        let mut list = ListState::default();
        assert!(list.scroll(1.0, 12));
        assert!(list.scroll(1.0, 12));
        assert_eq!((list.selected(), list.visible(12)), (0, 2..10));
        assert!(list.scroll(-1.0, 12));
        assert_eq!((list.selected(), list.visible(12)), (0, 1..9));
        assert!(!list.scroll(0.0, 12));
        let mut fitting = ListState::default();
        assert!(
            !fitting.scroll(1.0, PAGE_SIZE),
            "a list that fits does not scroll"
        );
    }

    #[test]
    fn a_page_that_keeps_its_size_leaves_a_scrolled_window_alone() {
        let mut list = ListState::default();
        list.scroll(1.0, 12);
        list.scroll(1.0, 12);
        list.set_page_size(PAGE_SIZE, 12);
        assert_eq!(list.visible(12), 2..10);
        // Fewer rows than the window reaches pull it back.
        list.set_page_size(PAGE_SIZE, 9);
        assert_eq!(list.visible(9), 1..9);
    }

    #[test]
    fn selecting_the_first_row_shows_the_list_from_the_top() {
        let mut list = ListState::default();
        list.set_page_size(3, 10);
        list.move_by(6, 10);
        list.select_first();
        assert_eq!((list.selected(), list.visible(10)), (0, 0..3));
        assert_eq!(list.page_size(), 3);
    }

    #[test]
    fn the_wheel_shifts_window_and_selection_together() {
        let mut list = ListState::default();
        list.move_by(2, 12);
        assert!(list.wheel(3.5, 12));
        assert_eq!((list.selected(), list.window_start), (3, 1));
        assert!(list.wheel(-0.1, 12));
        assert_eq!((list.selected(), list.window_start), (2, 0));
    }

    #[test]
    fn the_wheel_stops_at_both_ends() {
        let mut list = ListState::default();
        assert!(!list.wheel(-1.0, 12));
        for _ in 0..4 {
            assert!(list.wheel(1.0, 12));
        }
        assert!(!list.wheel(1.0, 12));
        assert_eq!(list.window_start, 4);
        assert!(!list.wheel(0.0, 12));
    }

    #[test]
    fn the_wheel_does_nothing_on_a_list_that_fits() {
        let mut list = ListState::default();
        assert!(!list.wheel(1.0, PAGE_SIZE));
    }

    #[test]
    fn a_moved_selection_stays_on_its_entry_after_a_late_batch() {
        let mut set = ResultSet::default();
        set.apply_batch("catalog".into(), filled(3));
        let mut list = ListState::default();
        list.move_by(1, set.len());
        let previous = set.entries()[1].clone();

        set.apply_batch("late".into(), vec![entry("late", "top", 5000)]);
        list.keep_entry_after_merge(Some(&previous), set.entries());
        assert_eq!(set.entries()[list.selected()].id, previous.id);
        assert_eq!(list.selected(), 2);
    }

    #[test]
    fn a_selection_at_the_top_stays_at_the_top_after_a_late_batch() {
        let mut set = ResultSet::default();
        set.apply_batch("catalog".into(), filled(3));
        let mut list = ListState::default();
        let previous = set.entries()[0].clone();

        set.apply_batch("late".into(), vec![entry("late", "top", 5000)]);
        list.keep_entry_after_merge(Some(&previous), set.entries());
        assert_eq!(list.selected(), 0);
        assert_eq!(set.entries()[0].id, "top");
    }

    #[test]
    fn a_selection_whose_entry_left_keeps_its_index_within_bounds() {
        let mut set = ResultSet::default();
        set.apply_batch("catalog".into(), filled(10));
        let mut list = ListState::default();
        list.move_by(9, set.len());
        let previous = set.entries()[9].clone();

        set.apply_batch("catalog".into(), filled(4));
        list.keep_entry_after_merge(Some(&previous), set.entries());
        assert_eq!(list.selected(), 3);
        assert_eq!(list.window_start, 0);
    }
}
