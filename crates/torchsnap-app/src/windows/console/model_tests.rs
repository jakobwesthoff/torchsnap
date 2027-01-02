// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{AppContext as _, Entity, TestAppContext};
use torchsnap_base::console::{ThreadKey, ThreadKind};

use super::*;
use crate::models::gadgets::GadgetsModel;
use crate::test_support::app::on_test_executor;
use crate::test_support::console::FakeConsole;
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
use crate::test_support::pools::run_deferred_jobs;
use crate::test_support::settings::{FakeSettings, settings_model};

fn model(fake: &Arc<FakeConsole>, cx: &mut TestAppContext) -> Entity<ConsoleModel> {
    let port: Arc<dyn ConsolePort> = fake.clone();
    cx.update(|cx| {
        on_test_executor(cx);
        let settings = settings_model(FakeSettings::new([]), cx);
        let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings, cx);
        cx.new(|cx| ConsoleModel::new(port, gadgets, cx))
    })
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

/// The model over a console fake and a gadgets model that lists
/// `loaded`.
fn model_with_gadgets(
    loaded: &[&str],
    cx: &mut TestAppContext,
) -> (Entity<ConsoleModel>, Arc<FakeGadgets>, Entity<GadgetsModel>) {
    let console = FakeConsole::new();
    let gadgets = FakeGadgets::new(loaded.iter().map(|id| bundled(id, id)).collect());
    let (model, list) = cx.update(|cx| {
        on_test_executor(cx);
        let settings = settings_model(FakeSettings::new([]), cx);
        let list = gadgets_model(gadgets.clone(), settings, cx);
        let port: Arc<dyn ConsolePort> = console;
        let model = cx.new(|cx| ConsoleModel::new(port, list.clone(), cx));
        (model, list)
    });
    (model, gadgets, list)
}

/// The dot positions of `ids`, `None` for the host (`""`).
fn positions(
    model: &Entity<ConsoleModel>,
    ids: &[&str],
    cx: &mut TestAppContext,
) -> Vec<Option<usize>> {
    model.read_with(cx, |model, _| {
        ids.iter()
            .map(|id| {
                let source = if id.is_empty() {
                    Source::Torchsnap
                } else {
                    Source::Gadget((*id).to_owned())
                };
                model.dot_position(&source)
            })
            .collect()
    })
}

// The FNV-1a hashes of these ids modulo 16: bangs 0, clipboard 1,
// aardvark 3, weather 3, calculator 13, emoji 13.

#[gpui::test]
fn a_gadget_without_a_collision_gets_the_slot_its_id_hashes_to(cx: &mut TestAppContext) {
    let (model, ..) = model_with_gadgets(&["calculator", "bangs", "clipboard"], cx);
    assert_eq!(
        positions(&model, &["bangs", "clipboard", "calculator"], cx),
        [Some(0), Some(1), Some(13)]
    );
}

#[gpui::test]
fn the_host_has_no_dot(cx: &mut TestAppContext) {
    let (model, ..) = model_with_gadgets(&["bangs"], cx);
    assert_eq!(positions(&model, &[""], cx), [None]);
}

#[gpui::test]
fn of_two_colliding_gadgets_the_later_in_sorted_order_moves_on(cx: &mut TestAppContext) {
    // Listed in reverse: the assignment follows the sorted ids, not
    // the order of the list.
    let (model, ..) = model_with_gadgets(&["weather", "emoji", "calculator", "aardvark"], cx);
    assert_eq!(
        positions(&model, &["aardvark", "weather", "calculator", "emoji"], cx),
        [Some(3), Some(4), Some(13), Some(14)]
    );
}

#[gpui::test]
fn probing_wraps_from_the_last_slot_to_the_first(cx: &mut TestAppContext) {
    // "one" and "p" both hash to 15.
    let (model, ..) = model_with_gadgets(&["p", "one"], cx);
    assert_eq!(positions(&model, &["one", "p"], cx), [Some(15), Some(0)]);
}

#[gpui::test]
fn a_new_gadget_that_collides_with_nothing_moves_no_other(cx: &mut TestAppContext) {
    let (model, gadgets, list) = model_with_gadgets(&["calculator", "clipboard"], cx);
    let before = positions(&model, &["calculator", "clipboard"], cx);

    gadgets.set_gadgets(vec![
        bundled("calculator", "calculator"),
        bundled("clipboard", "clipboard"),
        bundled("bangs", "bangs"),
    ]);
    list.update(cx, |list, cx| list.reread_list(cx));
    cx.run_until_parked();

    assert_eq!(positions(&model, &["calculator", "clipboard"], cx), before);
    assert_eq!(positions(&model, &["bangs"], cx), [Some(0)]);
}

#[gpui::test]
fn installing_a_colliding_gadget_moves_only_that_one(cx: &mut TestAppContext) {
    let (model, gadgets, list) = model_with_gadgets(&["calculator", "clipboard"], cx);
    assert_eq!(
        positions(&model, &["calculator", "clipboard"], cx),
        [Some(13), Some(1)]
    );

    gadgets.set_gadgets(vec![
        bundled("calculator", "calculator"),
        bundled("clipboard", "clipboard"),
        bundled("emoji", "emoji"),
    ]);
    list.update(cx, |list, cx| list.reread_list(cx));
    cx.run_until_parked();

    assert_eq!(
        positions(&model, &["calculator", "clipboard", "emoji"], cx),
        [Some(13), Some(1), Some(14)]
    );
}

#[gpui::test]
fn a_new_model_with_the_same_gadgets_gives_the_same_colours(cx: &mut TestAppContext) {
    let loaded = ["weather", "emoji", "calculator", "aardvark", "bangs"];
    let (first, ..) = model_with_gadgets(&loaded, cx);
    let (second, ..) = model_with_gadgets(&loaded, cx);
    assert_eq!(
        positions(&first, &loaded, cx),
        positions(&second, &loaded, cx)
    );
    assert_eq!(
        positions(&first, &["aardvark", "weather"], cx),
        [Some(3), Some(4)]
    );
}

#[gpui::test]
fn seventeen_gadgets_use_every_colour_and_the_last_repeats_its_preferred_one(
    cx: &mut TestAppContext,
) {
    let ids: Vec<String> = (0..17).map(|n| format!("gadget-{n:02}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (model, ..) = model_with_gadgets(&refs, cx);
    let slots: Vec<usize> = positions(&model, &refs, cx)
        .into_iter()
        .map(|slot| slot.expect("loaded"))
        .collect();

    let first_sixteen: std::collections::BTreeSet<usize> = slots[..16].iter().copied().collect();
    assert_eq!(first_sixteen.len(), 16, "slots {slots:?}");
    // "gadget-16" hashes to 15, which "gadget-05" holds.
    assert_eq!(slots[16], 15);
}

#[gpui::test]
fn a_source_that_is_not_loaded_gets_its_preferred_slot(cx: &mut TestAppContext) {
    let (model, ..) = model_with_gadgets(&["clipboard"], cx);
    assert_eq!(
        positions(&model, &["emoji", "calculator"], cx),
        [Some(13), Some(13)]
    );
}

#[gpui::test]
fn clearing_the_buffer_keeps_the_gadgets_positions(cx: &mut TestAppContext) {
    let (model, ..) = model_with_gadgets(&["calculator", "emoji"], cx);
    model.update(cx, |model, cx| model.clear(cx));
    assert_eq!(
        positions(&model, &["calculator", "emoji"], cx),
        [Some(13), Some(14)]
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
fn typing_a_text_letter_by_letter_and_deleting_it_shows_the_rows_of_a_fresh_filter(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(
        vec![
            FakeConsole::record(Level::Info, None, "error one"),
            FakeConsole::record(Level::Info, None, "level"),
            FakeConsole::record(Level::Warn, None, "ERRATIC two"),
        ],
        0,
    );
    cx.run_until_parked();
    let seen = events(&model, cx);
    for (typed, expected) in [
        ("e", vec!["error one", "level", "ERRATIC two"]),
        ("er", vec!["error one", "ERRATIC two"]),
        ("err", vec!["error one", "ERRATIC two"]),
        ("erro", vec!["error one"]),
        ("err", vec!["error one", "ERRATIC two"]),
        ("", vec!["error one", "level", "ERRATIC two"]),
    ] {
        model.update(cx, |model, cx| model.set_text(typed, cx));
        assert_eq!(messages(&model, cx), expected, "{typed}");
    }
    // A record that arrives while the text is narrowing shows up.
    model.update(cx, |model, cx| model.set_text("er", cx));
    fake.send(
        vec![FakeConsole::record(Level::Info, None, "late error")],
        0,
    );
    cx.run_until_parked();
    model.update(cx, |model, cx| model.set_text("err", cx));
    assert_eq!(
        messages(&model, cx),
        ["error one", "ERRATIC two", "late error"]
    );
    assert_eq!(
        model.read_with(cx, |model, _| model.view().shown_count()),
        3
    );
    // Each change of the text resets the list for the window.
    let resets = seen
        .lock()
        .expect("single thread")
        .iter()
        .filter(|event| **event == ConsoleEvent::Reset)
        .count();
    assert_eq!(resets, 8);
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
fn with_the_console_off_the_model_starts_ended_and_subscribes_to_nothing(cx: &mut TestAppContext) {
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
fn numbered(seqs: std::ops::RangeInclusive<u64>) -> Vec<Arc<torchsnap_base::console::Record>> {
    seqs.map(|seq| {
        let mut record = torchsnap_base::console::Record::new(
            Level::Info,
            torchsnap_base::console::Origin::Host,
            "test",
            format!("record {seq}"),
        );
        record.seq = seq;
        Arc::new(record)
    })
    .collect()
}

fn select(
    model: &Entity<ConsoleModel>,
    step: RecordSelectionMove,
    cx: &mut TestAppContext,
) -> Option<usize> {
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
    assert_eq!(select(&model, RecordSelectionMove::First, cx), Some(0));
    assert_eq!(selected(&model, cx), Some(1));
}

#[gpui::test]
fn the_first_step_from_nothing_enters_the_list_at_the_end_it_points_to(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(numbered(1..=3), 0);
    cx.run_until_parked();
    assert_eq!(select(&model, RecordSelectionMove::Previous, cx), Some(2));
    model.update(cx, |model, cx| model.clear_selection(cx));
    assert_eq!(select(&model, RecordSelectionMove::Next, cx), Some(0));
    model.update(cx, |model, cx| model.clear_selection(cx));
    assert_eq!(
        select(&model, RecordSelectionMove::PagePrevious, cx),
        Some(2)
    );
    model.update(cx, |model, cx| model.clear_selection(cx));
    assert_eq!(select(&model, RecordSelectionMove::PageNext, cx), Some(0));
}

#[gpui::test]
fn steps_stop_at_both_ends(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(numbered(1..=3), 0);
    cx.run_until_parked();
    select(&model, RecordSelectionMove::First, cx);
    assert_eq!(select(&model, RecordSelectionMove::Previous, cx), Some(0));
    select(&model, RecordSelectionMove::Last, cx);
    assert_eq!(select(&model, RecordSelectionMove::Next, cx), Some(2));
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
    select(&model, RecordSelectionMove::First, cx);
    assert_eq!(select(&model, RecordSelectionMove::Next, cx), Some(2));
    assert_eq!(selected(&model, cx), Some(2));
    assert_eq!(select(&model, RecordSelectionMove::Previous, cx), Some(0));
}

#[gpui::test]
fn a_page_moves_by_a_page_of_records_and_stops_at_the_end(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(numbered(1..=25), 0);
    cx.run_until_parked();
    select(&model, RecordSelectionMove::First, cx);
    assert_eq!(
        select(&model, RecordSelectionMove::PageNext, cx),
        Some(PAGE_ROWS)
    );
    select(&model, RecordSelectionMove::PageNext, cx);
    assert_eq!(select(&model, RecordSelectionMove::PageNext, cx), Some(24));
    assert_eq!(
        select(&model, RecordSelectionMove::PagePrevious, cx),
        Some(14)
    );
}

#[gpui::test]
fn an_empty_list_has_nothing_to_select(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    cx.run_until_parked();
    assert_eq!(select(&model, RecordSelectionMove::Next, cx), None);
    assert_eq!(selected(&model, cx), None);
}

#[gpui::test]
fn the_selection_stays_on_its_record_while_records_arrive(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(numbered(1..=3), 0);
    cx.run_until_parked();
    select(&model, RecordSelectionMove::Previous, cx);
    select(&model, RecordSelectionMove::Previous, cx);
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
    select(&model, RecordSelectionMove::First, cx);

    let max = torchsnap_base::console::MAX_ROWS as u64;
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
    select(&model, RecordSelectionMove::Last, cx);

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
    select(&model, RecordSelectionMove::First, cx);

    model.update(cx, |model, cx| model.set_text("record 3", cx));

    assert_eq!(selected(&model, cx), None);
}

#[gpui::test]
fn clearing_the_buffer_ends_the_selection(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(numbered(1..=3), 0);
    cx.run_until_parked();
    select(&model, RecordSelectionMove::First, cx);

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
    select(&model, RecordSelectionMove::Last, cx);
    let message = model.read_with(cx, |model, _| {
        model.selected_record().map(|record| record.message.clone())
    });
    assert_eq!(message.as_deref(), Some("record 3"));
}

// ---- the crash note --------------------------------------------

fn crash_record() -> Arc<torchsnap_base::console::Record> {
    let mut record = torchsnap_base::console::Record::new(
        Level::Error,
        torchsnap_base::console::Origin::Host,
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
fn the_crash_note_is_taken_and_marked_on_the_pool(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    fake.set_crash_note(note());
    let gadgets = cx.update(|cx| {
        on_test_executor(cx);
        let settings = settings_model(FakeSettings::new([]), cx);
        gadgets_model(FakeGadgets::new(Vec::new()), settings, cx)
    });
    cx.set_global(AppPool::deferred());
    let port: Arc<dyn ConsolePort> = fake.clone();
    let _model = cx.new(|cx| ConsoleModel::new(port, gadgets, cx));
    fake.send(vec![crash_record()], 0);
    cx.run_until_parked();
    assert_eq!(fake.taken_notes(), 0, "the job waits for a thread");

    run_deferred_jobs();
    cx.run_until_parked();
    assert_eq!(fake.taken_notes(), 1);
    assert_eq!(fake.seen(), [], "the mark waits for a thread");

    run_deferred_jobs();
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

#[gpui::test]
fn a_thread_filter_rebuilds_the_list_and_clearing_it_brings_the_rows_back(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    let in_thread = |message: &str, threads: &[ThreadKey]| {
        let mut record = (*FakeConsole::record(Level::Info, None, message)).clone();
        record.threads = threads.to_vec();
        Arc::new(record)
    };
    let request = ThreadKey::new(ThreadKind::Request, 12);
    fake.send(
        vec![
            in_thread("in", std::slice::from_ref(&request)),
            in_thread("out", &[]),
            in_thread("in again", std::slice::from_ref(&request)),
        ],
        0,
    );
    cx.run_until_parked();
    let seen = events(&model, cx);

    model.update(cx, |model, cx| model.set_thread(Some(request), cx));

    assert_eq!(messages(&model, cx), ["in", "in again"]);
    assert_eq!(*seen.lock().expect("single thread"), [ConsoleEvent::Reset]);

    model.update(cx, |model, cx| model.set_thread(None, cx));

    assert_eq!(messages(&model, cx), ["in", "out", "in again"]);
}

#[gpui::test]
fn clearing_the_narrowing_drops_a_thread_filter_too(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    let request = ThreadKey::new(ThreadKind::Request, 12);
    let mut record = (*FakeConsole::record(Level::Info, None, "in")).clone();
    record.threads = vec![request.clone()];
    fake.send(
        vec![
            Arc::new(record),
            FakeConsole::record(Level::Info, None, "out"),
        ],
        0,
    );
    cx.run_until_parked();
    model.update(cx, |model, cx| model.set_thread(Some(request), cx));
    assert_eq!(messages(&model, cx), ["in"]);

    let cleared = model.update(cx, |model, cx| model.clear_narrowing(cx));

    assert!(cleared, "the thread narrowed the list");
    assert_eq!(messages(&model, cx), ["in", "out"]);
}

// ---- expanded details ---------------------------------------------

/// Records `seqs` that each carry one ready detail named after the record.
fn detailed(seqs: std::ops::RangeInclusive<u64>) -> Vec<Arc<torchsnap_base::console::Record>> {
    numbered(seqs)
        .into_iter()
        .map(|record| {
            let mut record = (*record).clone();
            record.details = vec![torchsnap_base::console::Detail::text_named(
                "request",
                format!("body of {}\nsecond line", record.seq),
            )];
            Arc::new(record)
        })
        .collect()
}

/// What the model holds for the record: `None` while it is collapsed,
/// `Some(None)` while its texts load and `Some(Some(texts))` once they are
/// there.
fn expansion(
    model: &Entity<ConsoleModel>,
    seq: u64,
    cx: &mut TestAppContext,
) -> Option<Option<Vec<String>>> {
    model.read_with(cx, |model, _| {
        model.details(seq).map(|details| match details {
            Details::Loading(_) => None,
            Details::Ready(texts) => Some(texts.iter().map(|text| text.to_string()).collect()),
        })
    })
}

fn toggle(model: &Entity<ConsoleModel>, seq: u64, cx: &mut TestAppContext) {
    model.update(cx, |model, cx| model.toggle_details(seq, cx));
}

#[gpui::test]
fn toggling_a_record_with_details_loads_its_texts_through_the_port(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=2), 0);
    cx.run_until_parked();
    cx.set_global(AppPool::deferred());

    toggle(&model, 2, cx);
    cx.run_until_parked();
    assert_eq!(expansion(&model, 2, cx), Some(None), "still loading");

    run_deferred_jobs();
    cx.run_until_parked();
    assert_eq!(
        expansion(&model, 2, cx),
        Some(Some(vec!["body of 2\nsecond line".to_owned()]))
    );
    assert_eq!(
        expansion(&model, 1, cx),
        None,
        "the other record stays shut"
    );
}

#[gpui::test]
fn toggling_an_expanded_record_collapses_it(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=1), 0);
    cx.run_until_parked();
    toggle(&model, 1, cx);
    cx.run_until_parked();

    toggle(&model, 1, cx);

    assert_eq!(expansion(&model, 1, cx), None);
}

#[gpui::test]
fn collapsing_while_the_texts_load_drops_them_when_they_arrive(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=1), 0);
    cx.run_until_parked();
    cx.set_global(AppPool::deferred());
    toggle(&model, 1, cx);
    toggle(&model, 1, cx);

    run_deferred_jobs();
    cx.run_until_parked();

    assert_eq!(expansion(&model, 1, cx), None);
}

#[gpui::test]
fn details_whose_job_is_lost_show_no_text(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=1), 0);
    cx.run_until_parked();
    cx.set_global(AppPool::failing());

    toggle(&model, 1, cx);
    cx.run_until_parked();

    assert_eq!(expansion(&model, 1, cx), Some(Some(Vec::new())));
}

#[gpui::test]
async fn a_copy_whose_job_is_lost_leaves_the_line_without_its_details(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    cx.set_global(AppPool::failing());
    let record = detailed(1..=1).remove(0);

    let text = model.read_with(cx, |model, cx| model.copy_text(record.clone(), cx));

    assert_eq!(text.await, View::copy_line(&record));
}

#[gpui::test]
fn a_record_without_details_does_not_expand(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(numbered(1..=1), 0);
    cx.run_until_parked();
    let seen = events(&model, cx);

    toggle(&model, 1, cx);

    assert_eq!(expansion(&model, 1, cx), None);
    assert!(seen.lock().expect("single thread").is_empty());
}

#[gpui::test]
fn a_toggle_and_the_arrival_of_the_texts_each_tell_the_window_to_measure_again(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=1), 0);
    cx.run_until_parked();
    let seen = events(&model, cx);

    toggle(&model, 1, cx);
    cx.run_until_parked();
    toggle(&model, 1, cx);

    assert_eq!(
        *seen.lock().expect("single thread"),
        [
            ConsoleEvent::DetailsChanged,
            ConsoleEvent::DetailsChanged,
            ConsoleEvent::DetailsChanged
        ]
    );
}

#[gpui::test]
fn an_expansion_stays_while_records_arrive(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=2), 0);
    cx.run_until_parked();
    toggle(&model, 2, cx);
    cx.run_until_parked();

    fake.send(numbered(3..=6), 0);
    cx.run_until_parked();

    assert!(expansion(&model, 2, cx).is_some());
}

#[gpui::test]
fn an_expansion_ends_with_its_evicted_record(cx: &mut TestAppContext) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=2), 0);
    cx.run_until_parked();
    toggle(&model, 1, cx);
    toggle(&model, 2, cx);
    cx.run_until_parked();

    // One record more than the ring holds pushes out the first only.
    let max = torchsnap_base::console::MAX_ROWS as u64;
    fake.send(numbered(3..=1 + max), 0);
    cx.run_until_parked();

    assert_eq!(expansion(&model, 1, cx), None, "evicted");
    assert!(expansion(&model, 2, cx).is_some(), "still in the ring");
}

#[gpui::test]
fn an_expansion_ends_when_a_filter_hides_its_record_and_when_the_buffer_clears(
    cx: &mut TestAppContext,
) {
    let fake = FakeConsole::new();
    let model = model(&fake, cx);
    fake.send(detailed(1..=2), 0);
    cx.run_until_parked();
    toggle(&model, 1, cx);
    toggle(&model, 2, cx);
    cx.run_until_parked();

    model.update(cx, |model, cx| model.set_text("record 2", cx));
    assert_eq!(expansion(&model, 1, cx), None, "hidden by the filter");
    assert!(expansion(&model, 2, cx).is_some());

    model.update(cx, |model, cx| model.clear(cx));
    assert_eq!(expansion(&model, 2, cx), None);
}
