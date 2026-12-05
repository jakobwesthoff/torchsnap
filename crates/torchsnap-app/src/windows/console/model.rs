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

use std::collections::VecDeque;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, Task};
use torchsnap_core::console::{Batch, Level, OpId, Row, Source, View};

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
