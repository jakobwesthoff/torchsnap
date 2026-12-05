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
#[path = "results_tests.rs"]
mod tests;
