// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ConsoleModel`: what the console window shows, fed by a stream of
//! batches from the port. It lives with the window and ends with it, so
//! the subscription in core closes when the window does (ADR 0037).
//!
//! The pure state (rows, filters, counts, copy texts) is core's
//! `console::View`. The model adds what the window needs around it: the
//! list of rows that pass the filters, indexable by position for the
//! virtual list, the pump task that applies batches, and the crash note.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use crate::windows::tokens::GADGET_DOT_COUNT;
use futures::StreamExt as _;
use gpui::{App, Context, Entity, EventEmitter, Subscription, Task};
use torchsnap_base::console::{Batch, Level, OpId, Record, Row, Source, ThreadKey, View};

use crate::models::gadgets::GadgetsModel;
use crate::ports::console::{ConsolePort, CrashNote};
use crate::services::app_pool::AppPool;

/// The target of the record the adapter writes for an unseen crash.
const CRASH_TARGET: &str = "app.crash";

/// What a window has to do to its list after the model changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleEvent {
    /// Rows left the front of the visible list and others joined the
    /// back.
    Rows {
        removed_front: usize,
        appended: usize,
    },
    /// The visible list was rebuilt: a filter changed or the buffer was
    /// cleared.
    Reset,
    /// Collection stopped. No record will arrive any more.
    Ended,
    /// A row's own copy button was clicked. The window copies the record
    /// with the number, details included.
    CopyRequested(u64),
    /// A row was expanded or collapsed, or the text of an expanded row
    /// arrived, so the row has another height.
    DetailsChanged,
}

/// An expanded row's details.
pub enum Details {
    /// The port resolves the texts. The task ends when the row collapses.
    Loading(Task<()>),
    /// The text of each detail, in the order of the record's details.
    Ready(Vec<Arc<str>>),
}

impl EventEmitter<ConsoleEvent> for ConsoleModel {}

/// How many records Page Up and Page Down move the selection by while the
/// list has not been laid out and so cannot say how many rows it shows.
pub const PAGE_ROWS: usize = 10;

/// Where a key moves the selection to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordSelectionMove {
    Previous,
    Next,
    PagePrevious,
    PageNext,
    First,
    Last,
}

/// Where the crash note is on its way to the screen. `crash.seen` is
/// written once the note was both prepared by the port and displayed.
#[derive(Default)]
struct CrashProgress {
    note: Option<CrashNote>,
    displayed: bool,
    marked: bool,
}

/// The colour a gadget id asks for: FNV-1a over its UTF-8 bytes, modulo
/// the number of colours. The hash is written out because the colours are
/// part of what users learn, and `std`'s hashers may change between Rust
/// releases.
fn preferred_slot(id: &str) -> usize {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let hash = id.bytes().fold(OFFSET_BASIS, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    });
    (hash % GADGET_DOT_COUNT as u64) as usize
}

/// Gives every gadget a colour slot. Gadgets are served in sorted id order,
/// each taking its preferred slot or the next free one after it (wrapping),
/// so a gadget moves only when an earlier one collides with it. Past
/// [`GADGET_DOT_COUNT`] gadgets no slot is free and the rest keep their
/// preferred one.
fn assign_dot_slots<'a>(ids: impl Iterator<Item = &'a str>) -> BTreeMap<String, usize> {
    let sorted: BTreeSet<&str> = ids.collect();
    let mut taken = [false; GADGET_DOT_COUNT];
    let mut slots = BTreeMap::new();
    for id in sorted {
        let preferred = preferred_slot(id);
        let slot = (0..GADGET_DOT_COUNT)
            .map(|step| (preferred + step) % GADGET_DOT_COUNT)
            .find(|slot| !taken[*slot])
            .unwrap_or(preferred);
        taken[slot] = true;
        slots.insert(id.to_owned(), slot);
    }
    slots
}

pub struct ConsoleModel {
    port: Arc<dyn ConsolePort>,
    view: View,
    /// The rows that pass the filters, in order.
    visible: VecDeque<Row>,
    open: bool,
    /// The row under the pointer, which shows its copy button.
    hovered: Option<u64>,
    /// The record the keyboard selected, by sequence number. A position
    /// would point at another record after rows arrive, leave the front or
    /// a filter changes. Gap markers carry no number and are never
    /// selected.
    selected: Option<u64>,
    /// The rows that show their details, by the record's sequence number
    /// like the selection. They end with the record: when it leaves the
    /// visible rows because it was evicted or a filter hides it.
    expanded: BTreeMap<u64, Details>,
    /// The dot colour of every loaded gadget, assigned by
    /// [`assign_dot_slots`]. It follows the loaded set, not the records, so
    /// clearing the buffer or evicting records recolours nothing.
    dot_slots: BTreeMap<String, usize>,
    /// Kept so the list the slots follow lives as long as the model.
    _gadgets: Entity<GadgetsModel>,
    _loaded: Subscription,
    crash: CrashProgress,
    _pump: Task<()>,
    _crash_task: Task<()>,
}

impl ConsoleModel {
    /// Subscribes to the port and asks for the crash note. With the
    /// console off there is no stream and the model starts ended.
    pub fn new(
        port: Arc<dyn ConsolePort>,
        gadgets: Entity<GadgetsModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let stream = port.stream();
        let open = stream.is_some();
        let pump_task = match stream {
            Some(stream) => cx.spawn(async move |this, cx| {
                let mut stream = std::pin::pin!(stream);
                while let Some(batch) = stream.next().await {
                    if this.update(cx, |model, cx| model.apply(batch, cx)).is_err() {
                        return;
                    }
                }
                torchsnap_ui::released::ignore_released(this.update(cx, |model, cx| model.end(cx)));
            }),
            None => Task::ready(()),
        };
        // The note arrives through the stream like any record; the answer
        // here only tells the model which file mark to write once it was
        // shown.
        let crash_task = if open {
            let asked = AppPool::of(cx).run(cx, {
                let port = port.clone();
                move || port.take_crash_note()
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Some(note)) = asked.await {
                    torchsnap_ui::released::ignore_released(this.update(cx, |model, cx| {
                        model.crash.note = Some(note);
                        model.mark_crash_if_shown(cx);
                    }));
                }
            })
        } else {
            Task::ready(())
        };
        Self {
            port,
            view: View::new(),
            visible: VecDeque::new(),
            open,
            hovered: None,
            selected: None,
            expanded: BTreeMap::new(),
            dot_slots: assign_dot_slots(gadgets.read(cx).gadgets().iter().map(|g| g.id.as_str())),
            _loaded: cx.observe(&gadgets, |model, gadgets, cx| {
                let loaded = gadgets.read(cx).gadgets();
                let slots = assign_dot_slots(loaded.iter().map(|gadget| gadget.id.as_str()));
                if slots != model.dot_slots {
                    model.dot_slots = slots;
                    cx.notify();
                }
            }),
            _gadgets: gadgets,
            crash: CrashProgress::default(),
            _pump: pump_task,
            _crash_task: crash_task,
        }
    }

    // ---- reading ------------------------------------------------

    pub fn view(&self) -> &View {
        &self.view
    }

    /// Whether records can still arrive.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The number of rows that pass the filters.
    pub fn row_count(&self) -> usize {
        self.visible.len()
    }

    pub fn row(&self, index: usize) -> Option<&Row> {
        self.visible.get(index)
    }

    /// The nearest record above the row at `index`, gap markers skipped.
    pub fn previous_record(&self, index: usize) -> Option<&Arc<Record>> {
        self.visible
            .iter()
            .take(index)
            .rev()
            .find_map(|row| match row {
                Row::Record(record) => Some(record),
                Row::Gap { .. } => None,
            })
    }

    /// Every visible row as one line, for "Copy all".
    pub fn copy_all(&self) -> String {
        self.view.copy_all()
    }

    /// The colour slot of the source's dot. The host is no gadget and has
    /// none. A gadget that is not loaded any more (it logged before it
    /// went) keeps the colour its id hashes to.
    pub fn dot_position(&self, source: &Source) -> Option<usize> {
        match source {
            Source::Torchsnap => None,
            Source::Gadget(id) => Some(
                self.dot_slots
                    .get(id)
                    .copied()
                    .unwrap_or_else(|| preferred_slot(id)),
            ),
        }
    }

    pub fn hovered(&self) -> Option<u64> {
        self.hovered
    }

    /// The pointer entered or left the row with sequence number `seq`.
    pub fn set_hovered(&mut self, seq: u64, hovered: bool, cx: &mut Context<Self>) {
        let next = if hovered {
            Some(seq)
        } else if self.hovered == Some(seq) {
            None
        } else {
            return;
        };
        if self.hovered != next {
            self.hovered = next;
            cx.notify();
        }
    }

    pub fn selected(&self) -> Option<u64> {
        self.selected
    }

    /// The position of the selected record in the visible rows.
    pub fn selected_index(&self) -> Option<usize> {
        let seq = self.selected?;
        self.visible
            .iter()
            .position(|row| matches!(row, Row::Record(record) if record.seq == seq))
    }

    /// The visible record with this number.
    pub fn record(&self, seq: u64) -> Option<Arc<Record>> {
        self.visible.iter().find_map(|row| match row {
            Row::Record(record) if record.seq == seq => Some(record.clone()),
            _ => None,
        })
    }

    /// What a copy of `record` puts on the clipboard, resolved off the main
    /// thread. When the job is lost, the line without its details.
    pub fn copy_text(&self, record: Arc<Record>, cx: &App) -> Task<String> {
        let port = self.port.clone();
        let text = AppPool::of(cx).run(cx, {
            let record = record.clone();
            move || port.copy_text(&record)
        });
        cx.spawn(async move |_| text.await.unwrap_or_else(|_| View::copy_line(&record)))
    }

    /// Asks the window to copy the record with this number: its line and
    /// its details. A row cannot reach the window, so it goes through the
    /// model.
    pub fn request_copy(&mut self, seq: u64, cx: &mut Context<Self>) {
        cx.emit(ConsoleEvent::CopyRequested(seq));
    }

    /// The expansion of the record with this number, if it is expanded.
    pub fn details(&self, seq: u64) -> Option<&Details> {
        self.expanded.get(&seq)
    }

    /// Expands the record's row to its details, or collapses it. The texts
    /// are resolved off the main thread, and the row shows a loading note
    /// until they are there. When the job is lost, the list is empty. A
    /// record without details stays as it is.
    pub fn toggle_details(&mut self, seq: u64, cx: &mut Context<Self>) {
        if self.expanded.remove(&seq).is_none() {
            let Some(record) = self.record(seq).filter(|record| !record.details.is_empty()) else {
                return;
            };
            let port = self.port.clone();
            let texts = AppPool::of(cx).run(cx, move || port.detail_texts(&record));
            let task = cx.spawn(async move |this, cx| {
                let texts = texts.await.unwrap_or_default();
                torchsnap_ui::released::ignore_released(this.update(cx, |model, cx| {
                    // A collapse in the meantime dropped the entry and this
                    // task with it, so the entry is there.
                    if let Some(details) = model.expanded.get_mut(&seq) {
                        *details = Details::Ready(texts);
                        cx.emit(ConsoleEvent::DetailsChanged);
                        cx.notify();
                    }
                }));
            });
            self.expanded.insert(seq, Details::Loading(task));
        }
        cx.emit(ConsoleEvent::DetailsChanged);
        cx.notify();
    }

    pub fn selected_record(&self) -> Option<Arc<Record>> {
        match self.visible.get(self.selected_index()?)? {
            Row::Record(record) => Some(record.clone()),
            Row::Gap { .. } => None,
        }
    }

    /// Moves the selection and answers with the row to scroll into view.
    /// With nothing selected, forward steps start at the first record and
    /// backward steps at the last. The answer is `None` when no record is
    /// visible. The page steps move by `page` records.
    pub fn select(
        &mut self,
        step: RecordSelectionMove,
        page: usize,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let records: Vec<(usize, u64)> = self
            .visible
            .iter()
            .enumerate()
            .filter_map(|(ix, row)| match row {
                Row::Record(record) => Some((ix, record.seq)),
                Row::Gap { .. } => None,
            })
            .collect();
        let last = records.len().checked_sub(1)?;
        let current = self
            .selected
            .and_then(|seq| records.iter().position(|&(_, other)| other == seq));
        let target = match (step, current) {
            (RecordSelectionMove::First, _) => 0,
            (RecordSelectionMove::Last, _) => last,
            (RecordSelectionMove::Next | RecordSelectionMove::PageNext, None) => 0,
            (RecordSelectionMove::Previous | RecordSelectionMove::PagePrevious, None) => last,
            (RecordSelectionMove::Next, Some(at)) => (at + 1).min(last),
            (RecordSelectionMove::Previous, Some(at)) => at.saturating_sub(1),
            (RecordSelectionMove::PageNext, Some(at)) => (at + page).min(last),
            (RecordSelectionMove::PagePrevious, Some(at)) => at.saturating_sub(page),
        };
        let (ix, seq) = records[target];
        self.selected = Some(seq);
        cx.notify();
        Some(ix)
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selected.take().is_some() {
            cx.notify();
        }
    }

    /// Drops the selection when its record is no longer in the visible
    /// rows, because it was evicted or a filter hides it.
    fn drop_selection_if_gone(&mut self) {
        if self.selected.is_some() && self.selected_index().is_none() {
            self.selected = None;
        }
    }

    /// Collapses the rows whose record is not among the visible rows any
    /// more.
    fn drop_expansions_of_gone_records(&mut self) {
        if self.expanded.is_empty() {
            return;
        }
        let visible: BTreeSet<u64> = self
            .visible
            .iter()
            .filter_map(|row| match row {
                Row::Record(record) => Some(record.seq),
                Row::Gap { .. } => None,
            })
            .collect();
        self.expanded.retain(|seq, _| visible.contains(seq));
    }

    // ---- feeding ------------------------------------------------

    fn apply(&mut self, batch: Batch, cx: &mut Context<Self>) {
        if batch
            .records
            .iter()
            .any(|record| record.target == CRASH_TARGET)
        {
            self.crash.displayed = true;
        }
        let applied = self.view.apply(batch);
        for _ in 0..applied.removed_front.min(self.visible.len()) {
            self.visible.pop_front();
        }
        let appended = applied.added.len();
        self.visible.extend(applied.added);
        if applied.removed_front > 0 {
            self.drop_selection_if_gone();
            self.drop_expansions_of_gone_records();
        }
        cx.emit(ConsoleEvent::Rows {
            removed_front: applied.removed_front,
            appended,
        });
        cx.notify();
        self.mark_crash_if_shown(cx);
    }

    /// The stream ended, which is when collection stops.
    fn end(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.emit(ConsoleEvent::Ended);
            cx.notify();
        }
    }

    /// Writes `crash.seen` once the note was displayed. The batch that
    /// carried the note is applied before this runs, so the marker never
    /// precedes the display.
    fn mark_crash_if_shown(&mut self, cx: &mut Context<Self>) {
        if self.crash.marked || !self.crash.displayed {
            return;
        }
        let Some(note) = self.crash.note.clone() else {
            return;
        };
        self.crash.marked = true;
        let port = self.port.clone();
        let marked = AppPool::of(cx).run(cx, move || port.mark_crash_seen(&note));
        cx.spawn(async move |_, _| {
            torchsnap_base::best_effort::discard(
                marked.await,
                "a mark that did not run leaves the note unseen, and the next start shows it again",
            );
        })
        .detach();
    }

    // ---- filters ------------------------------------------------

    fn refilter(&mut self, cx: &mut Context<Self>) {
        self.view.refilter(&mut self.visible);
        self.drop_selection_if_gone();
        self.drop_expansions_of_gone_records();
        cx.emit(ConsoleEvent::Reset);
        cx.notify();
    }

    pub fn set_level_shown(&mut self, level: Level, shown: bool, cx: &mut Context<Self>) {
        self.view.set_level_shown(level, shown);
        self.refilter(cx);
    }

    pub fn set_source_shown(&mut self, source: &Source, shown: bool, cx: &mut Context<Self>) {
        self.view.set_source_shown(source, shown);
        self.refilter(cx);
    }

    pub fn show_all_sources(&mut self, cx: &mut Context<Self>) {
        self.view.show_all_sources();
        self.refilter(cx);
    }

    pub fn only_source(&mut self, source: &Source, cx: &mut Context<Self>) {
        self.view.only_source(source);
        self.refilter(cx);
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.view.text() == text.to_lowercase() {
            return;
        }
        self.view.set_text(text);
        self.refilter(cx);
    }

    pub fn set_operation(&mut self, op: Option<OpId>, cx: &mut Context<Self>) {
        self.view.set_operation(op);
        self.refilter(cx);
    }

    pub fn set_thread(&mut self, thread: Option<ThreadKey>, cx: &mut Context<Self>) {
        self.view.set_thread(thread);
        self.refilter(cx);
    }

    /// Shows every source, every operation and every thread again. The text
    /// and the levels stay. A list that nothing narrows is left alone, so it keeps
    /// its scroll position. Says whether the list was narrowed.
    pub fn clear_narrowing(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.view.narrowed() {
            return false;
        }
        self.view.clear_narrowing();
        self.refilter(cx);
        true
    }

    /// Empties the buffer for every reader and this view, keeping the
    /// filters.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.port.clear();
        self.view.clear();
        self.refilter(cx);
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
