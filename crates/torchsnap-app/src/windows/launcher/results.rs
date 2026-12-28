// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The result list's state without any GPUI: per-source batches merged
//! into one sorted list, the selection, and the 8-row window over it.
//!
//! Ported from the React launcher as of `7181e771`: `useSearch.ts` (batches),
//! `compareEntries.ts` (order), `Launcher.tsx` (selection kept on a late
//! batch) and `useWindowedList.ts` (window and wheel), all under
//! `src/launcher/`.

use std::cmp::Ordering;
use std::ops::Range;

use crate::ports::launcher::{ResultSource, SourcedEntry};

/// Rows shown at once on a roomy screen, and the most a page ever holds:
/// the card's tallest page is this many rows.
pub const PAGE_SIZE: usize = 8;

/// A row with the place the launcher gave it when its batch arrived: the
/// batch's number in the search and the row's index in the batch.
#[derive(Debug, Clone, Copy)]
struct PlacedEntry<'a> {
    entry: &'a SourcedEntry,
    batch: u64,
    index: usize,
}

/// Score DESC, gadget id ASC in code point order, batch number ASC, index
/// in the batch ASC. No two rows of one search share a batch number and
/// an index, so the order is total.
fn compare_entries(a: &PlacedEntry, b: &PlacedEntry) -> Ordering {
    b.entry
        .score
        .cmp(&a.entry.score)
        .then_with(|| a.entry.source.cmp(&b.entry.source))
        .then_with(|| a.batch.cmp(&b.batch))
        .then_with(|| a.index.cmp(&b.index))
}

// =========================================================
// Merged results
// =========================================================

/// One source's rows, in the order the host sent them.
struct Batch {
    source: ResultSource,
    /// Counts up per search in arrival order. A batch that replaces its
    /// source keeps the number, so a refresh does not move its rows behind
    /// those of later batches.
    number: u64,
    entries: Vec<SourcedEntry>,
}

/// The entries of one search, one batch per result source.
///
/// Each batch arrives in the host's order: by score, gadget id and entry
/// id without a search prefix, and by score alone behind one, so rows of
/// equal score keep the order the gadget gave them. The batch number and
/// the index in [`compare_entries`] carry that order into the list.
#[derive(Default)]
pub struct ResultSet {
    batches: Vec<Batch>,
    /// The number the next new source's batch gets.
    next_number: u64,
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
        self.next_number = 0;
        self.sorted.clear();
    }

    /// Replaces the batch of `source`. An empty batch removes the source,
    /// so a gadget that stops matching drops its old rows; when the source
    /// sends rows again, they come as a new batch with a new number.
    pub fn apply_batch(&mut self, source: ResultSource, entries: Vec<SourcedEntry>) {
        let existing = self.batches.iter().position(|batch| batch.source == source);
        match (existing, entries.is_empty()) {
            (Some(index), true) => {
                self.batches.remove(index);
            }
            (Some(index), false) => self.batches[index].entries = entries,
            (None, true) => {}
            (None, false) => {
                self.batches.push(Batch {
                    source,
                    number: self.next_number,
                    entries,
                });
                self.next_number += 1;
            }
        }
        let mut placed: Vec<PlacedEntry> = self
            .batches
            .iter()
            .flat_map(|batch| {
                batch
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| PlacedEntry {
                        entry,
                        batch: batch.number,
                        index,
                    })
            })
            .collect();
        placed.sort_unstable_by(compare_entries);
        self.sorted = placed
            .into_iter()
            .map(|placed| placed.entry.clone())
            .collect();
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
    /// fits in the card (`ResultStops::rows_in`), and the page keys move by
    /// the same height.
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

    /// Shifts the window by `rows` rows, towards the end of the list when
    /// positive, and the selection with it so the highlight keeps its place
    /// on screen. Returns whether anything moved.
    pub fn wheel(&mut self, rows: isize, count: usize) -> bool {
        let new_start = self.shifted_start(rows, count);
        if new_start == self.window_start {
            return false;
        }
        let offset = self.selected as isize - self.window_start as isize;
        let new_selected = (new_start as isize + offset).clamp(0, count as isize - 1);
        self.window_start = new_start;
        self.selected = new_selected as usize;
        true
    }

    /// Shifts the window by `rows` rows and leaves the selection where it
    /// is, for while the selection is not on a row. Returns whether the
    /// window moved.
    pub fn scroll(&mut self, rows: isize, count: usize) -> bool {
        let new_start = self.shifted_start(rows, count);
        let moved = new_start != self.window_start;
        self.window_start = new_start;
        moved
    }

    /// The window's first row `rows` rows on, kept within the list.
    fn shifted_start(&self, rows: isize, count: usize) -> usize {
        let max_start = count.saturating_sub(self.page) as isize;
        (self.window_start as isize)
            .saturating_add(rows)
            .clamp(0, max_start) as usize
    }

    /// Keeps the selection on the same entry after a batch re-sorted the
    /// list. Only a selection the user moved is kept: at row 0 the
    /// selection stays on whatever ranks first, so a better late match
    /// takes the top.
    ///
    /// The entry is found by its address, gadget and id: a refresh can put
    /// rows above it or change its score, and its place in the list says
    /// nothing about which row it is.
    pub fn keep_entry_after_merge(
        &mut self,
        previous: Option<&SourcedEntry>,
        entries: &[SourcedEntry],
    ) {
        if self.selected > 0
            && let Some(previous) = previous
            && let Some(index) = entries
                .iter()
                .position(|entry| entry.source == previous.source && entry.id == previous.id)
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
/// `src/launcher/` at `7181e771`).
///
/// A target selects only when the pointer arrives on it from elsewhere, and
/// only by a move that changed the pointer's position. A key press that
/// moved the selection away from the target under the pointer is therefore
/// not undone by the next tiny move inside that target, nor by the move
/// event GPUI sends when the content scrolls under a still pointer. The
/// result list's targets are [`Hovered`]; a gadget view's are the host
/// paths of its actionables.
#[derive(Debug)]
pub struct HoverGate<T = Hovered> {
    under: Option<T>,
    position: Option<(f32, f32)>,
}

impl<T> Default for HoverGate<T> {
    fn default() -> Self {
        Self {
            under: None,
            position: None,
        }
    }
}

impl<T: PartialEq> HoverGate<T> {
    /// Whether a move event over `target` at `position` should select it.
    pub fn follows(&mut self, target: T, position: (f32, f32)) -> bool {
        if self.position.replace(position) == Some(position) {
            return false;
        }
        self.under.replace(target).as_ref() != self.under.as_ref()
    }

    /// Forgets what is under the pointer, for when the rows, the inline
    /// view or the tree of a view change: what is there now is new, and
    /// the next move may select it.
    pub fn rows_changed(&mut self) {
        self.under = None;
    }
}

// =========================================================
// Paging
// =========================================================

/// The height of a result row, the kit's list entry with one line of
/// subtitle.
pub(super) const ROW_HEIGHT: f32 = torchsnap_ui_kit::components::EntrySize::Single.height();

/// How many result rows fit `viewport` points, and at least one.
pub(super) fn rows_in(viewport: f32) -> usize {
    ((viewport.max(0.0) / ROW_HEIGHT).floor() as usize).max(1)
}

/// Where a page key takes the selection in the result list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PageTarget {
    Row(usize),
    /// The inline view above the first row.
    Inline,
    /// The selection stays.
    Stay,
}

/// Where a page key moves the selection from row `from`, or from the
/// inline view for `None`, through `count` rows of which a page shows
/// `page`. A page down from the inline view selects the last row of the
/// first page; one from a row moves a page of rows, at least one, and
/// stops at the last row. A page up moves a page back, and from the first
/// row reaches the inline view while one is live.
pub(super) fn page_target(
    from: Option<usize>,
    count: usize,
    page: usize,
    inline_live: bool,
    down: bool,
) -> PageTarget {
    let page = page.max(1);
    let Some(last) = count.checked_sub(1) else {
        return PageTarget::Stay;
    };
    match (from, down) {
        (None, true) => PageTarget::Row((page - 1).min(last)),
        (None, false) => PageTarget::Stay,
        (Some(row), true) if row >= last => PageTarget::Stay,
        (Some(row), true) => PageTarget::Row((row + page).min(last)),
        (Some(0), false) if inline_live => PageTarget::Inline,
        (Some(0), false) => PageTarget::Stay,
        (Some(row), false) => PageTarget::Row(row.saturating_sub(page)),
    }
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
