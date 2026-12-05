// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ConsoleModel`: what the console window shows, fed by a stream of
//! batches from the port. It lives with the window and ends with it, so
//! the subscription in core closes when the window does (ADR 0084).
//!
//! The pure state (rows, filters, counts, copy texts) is core's
//! `console::View`. The model adds what the window needs around it: the
//! list of rows that pass the filters, indexable by position for the
//! virtual list, the pump task that applies batches, and the crash note.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, Task};
use torchsnap_core::console::{Batch, Level, OpId, Record, Row, Source, View};

use crate::ports::console::{ConsolePort, CrashNote};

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
}

impl EventEmitter<ConsoleEvent> for ConsoleModel {}

/// How many records Page Up and Page Down move the selection by while the
/// list has not been laid out and so cannot say how many rows it shows.
pub const PAGE_ROWS: usize = 10;

/// Where a key moves the selection to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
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
    /// Every gadget that has written a record since the window opened,
    /// sorted. A gadget's position here picks its colour, so clearing the
    /// buffer or evicting its records does not recolour the others.
    gadgets: BTreeSet<String>,
    crash: CrashProgress,
    _pump: Task<()>,
    _crash_task: Task<()>,
}

impl ConsoleModel {
    /// Subscribes to the port and asks for the crash note. With the
    /// console off there is no stream and the model starts ended.
    pub fn new(port: Arc<dyn ConsolePort>, cx: &mut Context<Self>) -> Self {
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
                this.update(cx, |model, cx| model.end(cx)).ok();
            }),
            None => Task::ready(()),
        };
        // The note arrives through the stream like any record; the answer
        // here only tells the model which file mark to write once it was
        // shown.
        let crash_task = if open {
            let asked = port.take_crash_note();
            cx.spawn(async move |this, cx| {
                if let Some(note) = asked.await {
                    this.update(cx, |model, cx| {
                        model.crash.note = Some(note);
                        model.mark_crash_if_shown(cx);
                    })
                    .ok();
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
            gadgets: BTreeSet::new(),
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

    /// Every visible row as one line, for "Copy all".
    pub fn copy_all(&self) -> String {
        self.view.copy_all()
    }

    /// The source's place in the sorted list of gadgets the window has
    /// seen. The host is no gadget and has none.
    pub fn dot_position(&self, source: &Source) -> Option<usize> {
        match source {
            Source::Torchsnap => None,
            Source::Gadget(id) => self.gadgets.iter().position(|seen| seen == id),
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
    pub fn select(&mut self, step: Step, page: usize, cx: &mut Context<Self>) -> Option<usize> {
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
            (Step::First, _) => 0,
            (Step::Last, _) => last,
            (Step::Next | Step::PageNext, None) => 0,
            (Step::Previous | Step::PagePrevious, None) => last,
            (Step::Next, Some(at)) => (at + 1).min(last),
            (Step::Previous, Some(at)) => at.saturating_sub(1),
            (Step::PageNext, Some(at)) => (at + page).min(last),
            (Step::PagePrevious, Some(at)) => at.saturating_sub(page),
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

    // ---- feeding ------------------------------------------------

    fn apply(&mut self, batch: Batch, cx: &mut Context<Self>) {
        if batch
            .records
            .iter()
            .any(|record| record.target == CRASH_TARGET)
        {
            self.crash.displayed = true;
        }
        self.gadgets.extend(
            batch
                .records
                .iter()
                .filter_map(|record| record.gadget.clone()),
        );
        let applied = self.view.apply(batch);
        for _ in 0..applied.removed_front.min(self.visible.len()) {
            self.visible.pop_front();
        }
        let appended = applied.added.len();
        self.visible.extend(applied.added);
        if applied.removed_front > 0 {
            self.drop_selection_if_gone();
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
        let marked = self.port.mark_crash_seen(note);
        cx.spawn(async move |_, _| marked.await).detach();
    }

    // ---- filters ------------------------------------------------

    fn refilter(&mut self, cx: &mut Context<Self>) {
        self.visible = self.view.visible_rows().into_iter().cloned().collect();
        self.drop_selection_if_gone();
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

    /// Empties the buffer for every reader and this view, keeping the
    /// filters.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.port.clear();
        self.view.clear();
        self.refilter(cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Entity, TestAppContext};

    use super::*;
    use crate::test_support::console::FakeConsole;

    fn model(fake: &Arc<FakeConsole>, cx: &mut TestAppContext) -> Entity<ConsoleModel> {
        let port: Arc<dyn ConsolePort> = fake.clone();
        cx.update(|cx| cx.new(|cx| ConsoleModel::new(port, cx)))
    }

    fn messages(model: &Entity<ConsoleModel>, cx: &mut TestAppContext) -> Vec<String> {
        model.read_with(cx, |model, _| {
            (0..model.row_count())
                .map(|ix| match model.row(ix).expect("in range") {
                    Row::Record(record) => record.message.clone(),
                    Row::Gap { missed } => format!("gap {missed}"),
                })
                .collect()
        })
    }

    fn events(
        model: &Entity<ConsoleModel>,
        cx: &mut TestAppContext,
    ) -> Arc<std::sync::Mutex<Vec<ConsoleEvent>>> {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        cx.update(|cx| {
            cx.subscribe(model, move |_, event: &ConsoleEvent, _| {
                sink.lock().expect("single thread").push(*event);
            })
            .detach();
        });
        seen
    }

    #[gpui::test]
    fn the_history_comes_first_and_live_records_follow_without_a_gap(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        fake.hold(vec![FakeConsole::record(Level::Info, None, "held")]);
        let model = model(&fake, cx);
        cx.run_until_parked();
        fake.send(vec![FakeConsole::record(Level::Info, None, "live")], 0);
        cx.run_until_parked();
        assert_eq!(messages(&model, cx), ["held", "live"]);
    }

    fn from_gadget(gadget: Option<&str>) -> Arc<torchsnap_core::console::Record> {
        FakeConsole::record(Level::Info, gadget, "x")
    }

    fn positions(
        model: &Entity<ConsoleModel>,
        gadgets: &[Option<&str>],
        cx: &mut TestAppContext,
    ) -> Vec<Option<usize>> {
        model.read_with(cx, |model, _| {
            gadgets
                .iter()
                .map(|gadget| {
                    let source =
                        gadget.map_or(Source::Torchsnap, |id| Source::Gadget(id.to_owned()));
                    model.dot_position(&source)
                })
                .collect()
        })
    }

    #[gpui::test]
    fn a_gadgets_dot_position_is_its_place_among_the_sorted_gadgets_seen(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(
            vec![
                from_gadget(Some("emoji")),
                from_gadget(None),
                from_gadget(Some("calculator")),
            ],
            0,
        );
        cx.run_until_parked();
        let all = [None, Some("calculator"), Some("emoji"), Some("unseen")];
        assert_eq!(positions(&model, &all, cx), [None, Some(0), Some(1), None]);

        // A gadget that sorts first moves the others down by one: the
        // colours are stable only while the set of gadgets is.
        fake.send(vec![from_gadget(Some("aardvark"))], 0);
        cx.run_until_parked();
        assert_eq!(positions(&model, &all, cx), [None, Some(1), Some(2), None]);
    }

    #[gpui::test]
    fn clearing_the_buffer_keeps_the_gadgets_positions(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(vec![from_gadget(Some("b")), from_gadget(Some("a"))], 0);
        cx.run_until_parked();

        model.update(cx, |model, cx| model.clear(cx));

        assert_eq!(
            positions(&model, &[Some("a"), Some("b")], cx),
            [Some(0), Some(1)]
        );
    }

    #[gpui::test]
    fn trace_is_hidden_until_its_pill_is_switched_on(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(
            vec![
                FakeConsole::record(Level::Debug, None, "debug"),
                FakeConsole::record(Level::Trace, None, "trace"),
            ],
            0,
        );
        cx.run_until_parked();
        assert_eq!(messages(&model, cx), ["debug"]);
        model.update(cx, |model, cx| {
            model.set_level_shown(Level::Trace, true, cx)
        });
        assert_eq!(messages(&model, cx), ["debug", "trace"]);
    }

    #[gpui::test]
    fn unchecking_one_source_from_all_hides_only_that_one(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(
            vec![
                FakeConsole::record(Level::Info, Some("a"), "from a"),
                FakeConsole::record(Level::Info, Some("b"), "from b"),
                FakeConsole::record(Level::Info, Some("c"), "from c"),
            ],
            0,
        );
        cx.run_until_parked();
        model.update(cx, |model, cx| {
            model.set_source_shown(&Source::Gadget("b".into()), false, cx);
        });
        assert_eq!(messages(&model, cx), ["from a", "from c"]);
    }

    #[gpui::test]
    fn a_batch_that_missed_records_shows_a_marker_and_hides_no_row(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(vec![FakeConsole::record(Level::Info, None, "one")], 0);
        fake.send(vec![FakeConsole::record(Level::Info, None, "two")], 7);
        cx.run_until_parked();
        assert_eq!(messages(&model, cx), ["one", "gap 7", "two"]);
        assert_eq!(model.read_with(cx, |model, _| model.view().missed()), 7);
    }

    #[gpui::test]
    fn a_batch_tells_the_window_how_many_rows_to_append(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        let seen = events(&model, cx);
        fake.send(
            vec![
                FakeConsole::record(Level::Info, None, "a"),
                FakeConsole::record(Level::Trace, None, "hidden"),
            ],
            0,
        );
        cx.run_until_parked();
        assert_eq!(
            *seen.lock().expect("single thread"),
            [ConsoleEvent::Rows {
                removed_front: 0,
                appended: 1
            }]
        );
    }

    #[gpui::test]
    fn clearing_empties_the_port_and_the_rows_and_keeps_the_filters(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(vec![FakeConsole::record(Level::Info, None, "a")], 0);
        cx.run_until_parked();
        model.update(cx, |model, cx| {
            model.set_level_shown(Level::Info, false, cx)
        });
        let seen = events(&model, cx);

        model.update(cx, |model, cx| model.clear(cx));

        assert_eq!(fake.clears(), 1);
        assert_eq!(model.read_with(cx, |model, _| model.row_count()), 0);
        assert!(model.read_with(cx, |model, _| !model.view().level_shown(Level::Info)));
        assert_eq!(*seen.lock().expect("single thread"), [ConsoleEvent::Reset]);
    }

    #[gpui::test]
    fn the_text_filter_narrows_the_rows(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(
            vec![
                FakeConsole::record(Level::Info, None, "Loaded hello"),
                FakeConsole::record(Level::Info, None, "Enabled world"),
            ],
            0,
        );
        cx.run_until_parked();
        model.update(cx, |model, cx| model.set_text("LOADED", cx));
        assert_eq!(messages(&model, cx), ["Loaded hello"]);
    }

    #[gpui::test]
    fn the_end_of_the_stream_closes_the_model_and_says_so(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        let seen = events(&model, cx);
        cx.run_until_parked();
        assert!(model.read_with(cx, |model, _| model.is_open()));

        fake.stop_collecting();
        cx.run_until_parked();

        assert!(model.read_with(cx, |model, _| !model.is_open()));
        assert_eq!(*seen.lock().expect("single thread"), [ConsoleEvent::Ended]);
    }

    #[gpui::test]
    fn with_the_console_off_the_model_starts_ended_and_subscribes_to_nothing(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeConsole::off();
        let model = model(&fake, cx);
        cx.run_until_parked();
        assert!(model.read_with(cx, |model, _| !model.is_open()));
        assert_eq!(fake.open_streams(), 0);
    }

    #[gpui::test]
    fn dropping_the_model_closes_the_stream(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        cx.run_until_parked();
        assert_eq!(fake.open_streams(), 1);

        drop(model);
        cx.update(|_| {});
        cx.run_until_parked();

        assert_eq!(fake.open_streams(), 0);
    }

    // ---- the selection ---------------------------------------------

    /// Records with distinct sequence numbers, which the selection is
    /// keyed by and the fake port does not assign.
    fn numbered(seqs: std::ops::RangeInclusive<u64>) -> Vec<Arc<torchsnap_core::console::Record>> {
        seqs.map(|seq| {
            let mut record = torchsnap_core::console::Record::new(
                Level::Info,
                torchsnap_core::console::Origin::Host,
                "test",
                format!("record {seq}"),
            );
            record.seq = seq;
            Arc::new(record)
        })
        .collect()
    }

    fn select(model: &Entity<ConsoleModel>, step: Step, cx: &mut TestAppContext) -> Option<usize> {
        model.update(cx, |model, cx| model.select(step, PAGE_ROWS, cx))
    }

    fn selected(model: &Entity<ConsoleModel>, cx: &mut TestAppContext) -> Option<u64> {
        model.read_with(cx, |model, _| model.selected())
    }

    #[gpui::test]
    fn nothing_is_selected_until_a_key_selects(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        assert_eq!(selected(&model, cx), None);
        assert_eq!(select(&model, Step::First, cx), Some(0));
        assert_eq!(selected(&model, cx), Some(1));
    }

    #[gpui::test]
    fn the_first_step_from_nothing_enters_the_list_at_the_end_it_points_to(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        assert_eq!(select(&model, Step::Previous, cx), Some(2));
        model.update(cx, |model, cx| model.clear_selection(cx));
        assert_eq!(select(&model, Step::Next, cx), Some(0));
        model.update(cx, |model, cx| model.clear_selection(cx));
        assert_eq!(select(&model, Step::PagePrevious, cx), Some(2));
        model.update(cx, |model, cx| model.clear_selection(cx));
        assert_eq!(select(&model, Step::PageNext, cx), Some(0));
    }

    #[gpui::test]
    fn steps_stop_at_both_ends(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        select(&model, Step::First, cx);
        assert_eq!(select(&model, Step::Previous, cx), Some(0));
        select(&model, Step::Last, cx);
        assert_eq!(select(&model, Step::Next, cx), Some(2));
        assert_eq!(selected(&model, cx), Some(3));
    }

    #[gpui::test]
    fn steps_skip_gap_markers_and_report_the_row_index(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=1), 0);
        fake.send(numbered(2..=2), 4);
        cx.run_until_parked();
        // Rows: record 1, gap, record 2.
        select(&model, Step::First, cx);
        assert_eq!(select(&model, Step::Next, cx), Some(2));
        assert_eq!(selected(&model, cx), Some(2));
        assert_eq!(select(&model, Step::Previous, cx), Some(0));
    }

    #[gpui::test]
    fn a_page_moves_by_a_page_of_records_and_stops_at_the_end(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=25), 0);
        cx.run_until_parked();
        select(&model, Step::First, cx);
        assert_eq!(select(&model, Step::PageNext, cx), Some(PAGE_ROWS));
        select(&model, Step::PageNext, cx);
        assert_eq!(select(&model, Step::PageNext, cx), Some(24));
        assert_eq!(select(&model, Step::PagePrevious, cx), Some(14));
    }

    #[gpui::test]
    fn an_empty_list_has_nothing_to_select(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        cx.run_until_parked();
        assert_eq!(select(&model, Step::Next, cx), None);
        assert_eq!(selected(&model, cx), None);
    }

    #[gpui::test]
    fn the_selection_stays_on_its_record_while_records_arrive(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        select(&model, Step::Previous, cx);
        select(&model, Step::Previous, cx);
        assert_eq!(selected(&model, cx), Some(2));

        fake.send(numbered(4..=6), 0);
        cx.run_until_parked();

        assert_eq!(selected(&model, cx), Some(2));
        assert_eq!(
            model.read_with(cx, |model, _| model.selected_index()),
            Some(1)
        );
    }

    #[gpui::test]
    fn the_selection_ends_when_its_record_is_evicted(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        select(&model, Step::First, cx);

        let max = torchsnap_core::console::MAX_ROWS as u64;
        fake.send(numbered(4..=3 + max), 0);
        cx.run_until_parked();

        assert_eq!(selected(&model, cx), None);
    }

    #[gpui::test]
    fn the_selection_survives_a_filter_that_keeps_its_record(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        select(&model, Step::Last, cx);

        model.update(cx, |model, cx| model.set_text("record 3", cx));

        assert_eq!(selected(&model, cx), Some(3));
        assert_eq!(
            model.read_with(cx, |model, _| model.selected_index()),
            Some(0)
        );
    }

    #[gpui::test]
    fn the_selection_ends_when_a_filter_hides_its_record(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        select(&model, Step::First, cx);

        model.update(cx, |model, cx| model.set_text("record 3", cx));

        assert_eq!(selected(&model, cx), None);
    }

    #[gpui::test]
    fn clearing_the_buffer_ends_the_selection(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        select(&model, Step::First, cx);

        model.update(cx, |model, cx| model.clear(cx));

        assert_eq!(selected(&model, cx), None);
    }

    #[gpui::test]
    fn the_selected_record_is_there_to_copy_and_filter_by(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let model = model(&fake, cx);
        fake.send(numbered(1..=3), 0);
        cx.run_until_parked();
        assert!(model.read_with(cx, |model, _| model.selected_record().is_none()));
        select(&model, Step::Last, cx);
        let message = model.read_with(cx, |model, _| {
            model.selected_record().map(|record| record.message.clone())
        });
        assert_eq!(message.as_deref(), Some("record 3"));
    }

    // ---- the crash note --------------------------------------------

    fn crash_record() -> Arc<torchsnap_core::console::Record> {
        let mut record = torchsnap_core::console::Record::new(
            Level::Error,
            torchsnap_core::console::Origin::Host,
            CRASH_TARGET,
            "Torchsnap crashed",
        );
        record.seq = 1;
        Arc::new(record)
    }

    fn note() -> CrashNote {
        CrashNote {
            stamp: "42".to_owned(),
        }
    }

    #[gpui::test]
    fn the_crash_mark_is_written_after_the_note_was_displayed(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        fake.set_crash_note(note());
        let _model = model(&fake, cx);
        cx.run_until_parked();
        assert_eq!(fake.seen(), [], "nothing displayed yet");

        fake.send(vec![crash_record()], 0);
        cx.run_until_parked();

        assert_eq!(fake.seen(), [note()]);
    }

    #[gpui::test]
    fn the_crash_mark_is_written_once_whatever_arrives_next(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        fake.set_crash_note(note());
        let _model = model(&fake, cx);
        fake.send(vec![crash_record()], 0);
        cx.run_until_parked();
        fake.send(vec![FakeConsole::record(Level::Info, None, "later")], 0);
        cx.run_until_parked();
        assert_eq!(fake.seen().len(), 1);
    }

    #[gpui::test]
    fn a_window_that_never_gets_the_note_row_writes_no_mark(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        fake.set_crash_note(note());
        let _model = model(&fake, cx);
        fake.send(vec![FakeConsole::record(Level::Info, None, "other")], 0);
        cx.run_until_parked();
        assert_eq!(fake.seen(), []);
    }

    #[gpui::test]
    fn without_an_unseen_crash_no_mark_is_written(cx: &mut TestAppContext) {
        let fake = FakeConsole::new();
        let _model = model(&fake, cx);
        fake.send(vec![FakeConsole::record(Level::Info, None, "other")], 0);
        cx.run_until_parked();
        assert_eq!(fake.seen(), []);
    }

    #[gpui::test]
    fn with_the_console_off_the_note_is_not_taken(cx: &mut TestAppContext) {
        let fake = FakeConsole::off();
        fake.set_crash_note(note());
        let _model = model(&fake, cx);
        cx.run_until_parked();
        assert_eq!(fake.taken_notes(), 0);
        assert_eq!(fake.seen(), []);
    }
}
