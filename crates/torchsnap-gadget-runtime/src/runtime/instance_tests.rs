// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::runtime::wiring::InstanceWiring;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::views::CollectionExcerpt;

/// `trapped_because` for a call that hit no bound.
fn trapped(op: &Operation, step: &'static str, trap: wasmtime::Error) -> anyhow::Error {
    trapped_because(op, step, trap, None)
}

/// `guest_trapped_because` for a call that hit no bound.
fn guest_trapped(error: wasmtime::Error) -> anyhow::Error {
    guest_trapped_because(error, None)
}

// ---- slow-call reports and the gadget's card --------------

use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatusStore, HostNotes};

/// A report whose notes reach `notes` for the gadget "slowpoke".
fn report_on(notes: &Arc<GadgetStatusStore>) -> (SlowReport, torchsnap_base::console::Collector) {
    let collector = torchsnap_base::console::Collector::new(true);
    let notes = HostNotes::new(&gid("slowpoke"), Arc::clone(notes), collector.log());
    let report = SlowReport::new(collector.log(), Some(notes));
    (report, collector)
}

fn slow_note(notes: &GadgetStatusStore) -> Option<String> {
    torchsnap_gadget_services::host_api::gadget_status::notes_of(
        notes,
        &torchsnap_gadget_manifest::test_support::gid("slowpoke"),
    )
    .into_iter()
    .find(|(kind, _)| {
        *kind == torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall
    })
    .map(|(_, text)| text)
}

#[test]
fn a_slow_call_puts_a_note_on_the_card_and_its_end_clears_it() {
    let notes = Arc::new(GadgetStatusStore::default());
    let (report, _collector) = report_on(&notes);

    report.slow("search", Duration::from_secs(2), Duration::from_secs(60));
    let shown = slow_note(&notes).expect("the card shows the slow call");
    report.ended("search", Duration::from_millis(3_400), Ended::Returned);

    assert_eq!(
        shown,
        "Its search has run for more than 2 s. Searches skip the gadget until the call \
         ends, and Torchsnap stops the call if it runs longer than 60 s."
    );
    assert_eq!(slow_note(&notes), None, "the call is over");
}

// ---- what a call that was stopped says ---------------------

fn stopped() -> wasmtime::Error {
    wasmtime::Trap::Interrupt.into()
}

fn bounds_of_a_quick_call() -> CallBounds {
    CallBounds {
        time_limit: Duration::from_secs(60),
        memory_bytes: 256 * 1024 * 1024,
    }
}

/// A state in a quick call of 60 s.
fn state_in_a_quick_call() -> GadgetState {
    let mut state = GadgetState::default_for_test();
    state.budget.start(Instant::now(), Duration::from_secs(60));
    state
}

#[test]
fn a_call_stopped_at_its_time_limit_names_the_limit() {
    let state = state_in_a_quick_call();

    let hit = bound_hit(&state, &bounds_of_a_quick_call(), &stopped());

    assert_eq!(
        hit.as_deref(),
        Some("ran longer than its time limit of 60 s")
    );
}

#[test]
fn a_turn_off_is_named_over_the_time_limit() {
    let mut state = state_in_a_quick_call();
    state.budget.abort_handle().set();

    let hit = bound_hit(&state, &bounds_of_a_quick_call(), &stopped());

    assert_eq!(
        hit.as_deref(),
        Some("was stopped because the gadget was turned off")
    );
}

#[test]
fn a_gadget_that_holds_too_much_in_blobs_is_named() {
    let state = state_in_a_quick_call();

    let hit = bound_hit(&state, &bounds_of_a_quick_call(), &BlobBound::Held.into());

    assert_eq!(hit.as_deref(), Some("holds more than 1024 MiB of blobs"));
}

#[test]
fn a_retired_report_takes_the_note_of_a_call_that_never_ends() {
    let notes = Arc::new(GadgetStatusStore::default());
    let (report, _collector) = report_on(&notes);
    report.slow("update", Duration::from_secs(10), Duration::from_secs(120));

    report.retire("The gadget was turned off.");

    assert_eq!(slow_note(&notes), None);
}

#[test]
fn an_old_instance_end_does_not_touch_the_new_instance_note() {
    let notes = Arc::new(GadgetStatusStore::default());
    let (old, _old_records) = report_on(&notes);
    let (new, _new_records) = report_on(&notes);
    old.slow("update", Duration::from_secs(10), Duration::from_secs(120));
    old.retire("The gadget was turned off.");

    new.slow("search", Duration::from_secs(2), Duration::from_secs(60));
    old.ended("update", Duration::from_secs(30), Ended::Returned);
    old.slow("update", Duration::from_secs(10), Duration::from_secs(120));

    let shown = slow_note(&notes).expect("the new instance's note stays");
    assert!(shown.starts_with("Its search"), "{shown}");
}

#[test]
fn without_notes_a_slow_call_is_recorded_in_the_console_only() {
    let collector = torchsnap_base::console::Collector::new(true);
    let report = SlowReport::new(collector.log(), None);

    report.slow("search", Duration::from_secs(2), Duration::from_secs(60));
    report.ended("search", Duration::from_millis(2_500), Ended::Stopped);

    let messages: Vec<String> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.slow")
        .map(|record| record.message.clone())
        .collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[1], "Its search was stopped after 2.5 s.");
}

#[test]
fn a_returned_error_carries_the_gadgets_own_message() {
    let error = guest_returned_error("Amphetamine is not installed".into());

    assert_eq!(
        error.downcast_ref::<GadgetMessage>().map(|m| m.0.as_str()),
        Some("Amphetamine is not installed")
    );
    assert_eq!(
        format!("{error:#}"),
        "gadget enable() returned error: Amphetamine is not installed"
    );
}

#[test]
fn a_trapped_call_keeps_step_and_cause_on_one_line_and_logs_the_chain() {
    let collector = torchsnap_base::console::Collector::new(true);
    let op = collector.log().op("gadget.search");
    let trap = wasmtime::Error::msg("wasm trap: out of bounds")
        .context("error while executing at wasm backtrace:\n    0: 0x1f2 - search");

    let error = trapped(&op, "call the gadget's query.answer()", trap);
    op.finish("done");

    assert_eq!(
        format!("{error:#}"),
        "call the gadget's query.answer(): wasm trap: out of bounds"
    );
    let record = collector.records().pop().expect("the operation ends");
    let logged = record
        .fields
        .iter()
        .find(|(key, _)| key == "trap")
        .map(|(_, value)| value.to_string())
        .expect("the record carries the trap");
    assert!(
        logged.contains("wasm backtrace") && logged.contains("out of bounds"),
        "{logged}"
    );
}

#[test]
fn a_trap_carries_its_root_cause_and_keeps_the_whole_chain() {
    let trap = wasmtime::Error::msg("wasm trap: wasm `unreachable` instruction executed")
        .context("error while executing at wasm backtrace:\n    0: 0x1f2 - enable");

    let error = guest_trapped(trap);

    assert_eq!(
        error.downcast_ref::<GadgetMessage>().map(|m| m.0.as_str()),
        Some("wasm trap: wasm `unreachable` instruction executed")
    );
    let chain = format!("{error:#}");
    assert!(chain.starts_with("call the gadget's enable(): "), "{chain}");
    assert!(chain.contains("wasm backtrace"), "{chain}");
    assert!(
        chain.contains("`unreachable` instruction executed"),
        "{chain}"
    );
}

/// What wasmtime returns for a guest that hit `unreachable`: the trap
/// under a multi-line backtrace.
fn unreachable_trap() -> wasmtime::Error {
    wasmtime::Error::new(wasmtime::Trap::UnreachableCodeReached)
        .context("error while executing at wasm backtrace:\n    0: 0x1f2 - search")
}

#[test]
fn a_failed_call_keeps_a_typed_error_with_the_trap() {
    let collector = torchsnap_base::console::Collector::new(true);
    let op = collector.log().op("gadget.search");

    let error = trapped(&op, "call the gadget's query.answer()", unreachable_trap());
    op.finish("done");

    let failed = error
        .chain()
        .find_map(|link| link.downcast_ref::<GuestCallFailed>())
        .expect("the error carries the typed failure");
    assert_eq!(failed.trap(), Some(wasmtime::Trap::UnreachableCodeReached));
    assert!(
        format!("{:#}", failed.cause()).contains("wasm backtrace"),
        "the cause keeps the backtrace"
    );
    assert_eq!(
        format!("{error:#}"),
        "call the gadget's query.answer(): wasm trap: wasm `unreachable` instruction executed",
        "the footer line stays one line"
    );
}

#[test]
fn a_failed_call_names_the_operation_it_ran_under() {
    let collector = torchsnap_base::console::Collector::new(true);
    let op = collector.log().op("gadget.search");

    let error = trapped(&op, "call the gadget's query.answer()", unreachable_trap());
    let id = op.id();
    op.finish("done");

    let failed = error
        .chain()
        .find_map(|link| link.downcast_ref::<GuestCallFailed>())
        .expect("the error carries the typed failure");
    assert!(id.is_some(), "an enabled console numbers its operations");
    assert_eq!(failed.op(), id);
}

#[test]
fn a_failed_call_of_a_console_that_is_off_names_no_operation() {
    let collector = torchsnap_base::console::Collector::new(false);
    let op = collector.log().op("gadget.search");

    let error = trapped(&op, "call the gadget's query.answer()", unreachable_trap());
    op.finish("done");

    let failed = error
        .chain()
        .find_map(|link| link.downcast_ref::<GuestCallFailed>())
        .expect("the error carries the typed failure");
    assert_eq!(failed.op(), None);
}

#[test]
fn a_failure_of_a_host_import_is_a_guest_call_failure_without_a_trap() {
    let collector = torchsnap_base::console::Collector::new(true);
    let op = collector.log().op("gadget.search");

    let error = trapped(
        &op,
        "call the gadget's query.answer()",
        wasmtime::Error::msg("the sql handle is gone"),
    );
    op.finish("done");

    assert!(is_guest_call_failure(&error));
    let failed = error
        .chain()
        .find_map(|link| link.downcast_ref::<GuestCallFailed>())
        .expect("the error carries the typed failure");
    assert_eq!(failed.trap(), None);
}

#[test]
fn a_plain_error_is_no_guest_call_failure() {
    assert!(!is_guest_call_failure(&anyhow::anyhow!(
        "gadget execute() returned error: nope"
    )));
}

// ---- the lifetime of a counted call ------------------------

#[test]
fn the_idle_hook_runs_when_the_last_of_two_overlapping_calls_ends() {
    let idle = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook_idle = Arc::clone(&idle);
    let calls = Arc::new(RunningCalls::new(Box::new(move || {
        hook_idle.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    })));
    let first = CountedCall::new(&calls);
    let second = CountedCall::new(&calls);

    drop(first);

    assert_eq!(*calls.count.lock().unwrap(), 1);
    assert_eq!(
        idle.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "a call still runs"
    );
    drop(second);
    assert_eq!(*calls.count.lock().unwrap(), 0);
    assert_eq!(idle.load(std::sync::atomic::Ordering::SeqCst), 1);
}

// ---- what the host tells a view's update -------------------

#[test]
fn the_images_the_host_did_not_keep_ride_on_the_host_state() {
    let host = HostView {
        images_missing: vec!["a".to_owned(), "b".to_owned()],
        ..HostView::default()
    };

    let state = host_state(&host);

    assert_eq!(state.images_missing, ["a", "b"]);
}

#[test]
fn a_view_with_all_its_images_has_no_images_missing() {
    let state = host_state(&HostView::default());

    assert!(state.images_missing.is_empty());
    assert!(!state.resend);
    assert!(state.collections.is_empty());
}

#[test]
fn an_excerpt_carries_the_items_on_screen_as_a_start_and_a_count() {
    let host = HostView {
        excerpts: vec![CollectionExcerpt {
            key_path: "list".to_owned(),
            start: 10,
            count: 40,
            selected: Some("k".to_owned()),
            visible: 1_000..1_070,
        }],
        ..HostView::default()
    };

    let state = host_state(&host);

    let [collection] = state.collections.as_slice() else {
        panic!("one collection expected");
    };
    assert_eq!(collection.key_path, "list");
    assert_eq!((collection.start, collection.count), (10, 40));
    assert_eq!(collection.selected.as_deref(), Some("k"));
    let visible = collection
        .visible
        .as_ref()
        .expect("the host knows the items on screen");
    assert_eq!((visible.start, visible.count), (1_000, 70));
}

#[test]
fn an_empty_visible_range_is_a_count_of_zero_not_a_missing_range() {
    let host = HostView {
        excerpts: vec![CollectionExcerpt {
            key_path: "list".to_owned(),
            start: 0,
            count: 40,
            selected: None,
            visible: 5..5,
        }],
        ..HostView::default()
    };

    let state = host_state(&host);

    let visible = state.collections[0]
        .visible
        .as_ref()
        .expect("a range is sent");
    assert_eq!((visible.start, visible.count), (5, 0));
}

// ---- view calls through built fixtures ---------------------

use crate::runtime::WasmRuntime;
use torchsnap_base::console::testing::collecting_console;

const MINIMAL: &[u8] = include_bytes!("../../tests/fixtures/minimal-gadget/minimal_gadget.wasm");
const TRAPPING_EXECUTE: &[u8] =
    include_bytes!("../../tests/fixtures/trapping-execute-gadget/trapping_execute_gadget.wasm");
const VIEWS: &[u8] = include_bytes!("../../tests/fixtures/views-gadget/views_gadget.wasm");

/// An enabled instance of `wasm` and the console its records go to.
fn enabled(
    wasm: &[u8],
) -> (
    Arc<WasmRuntime>,
    WasmGadgetInstance,
    torchsnap_base::console::Collector,
) {
    let runtime = WasmRuntime::new(crate::runtime::Compiler::InProcess)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(wasm);
    let state = GadgetState::default_for_test();
    let (context, collector) = collecting_console();
    let instance = runtime
        .instantiate(
            &gid("fixture"),
            &component,
            &context,
            InstanceWiring::quiet(state.caps().clone()),
        )
        .expect("instantiate the fixture");
    instance.enable().expect("the fixture enables");
    (runtime, instance, collector)
}

fn open_request(view: &str) -> OpenView {
    OpenView {
        surface: Default::default(),
        view: view.to_owned(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

fn queued_ui(event: UiEvent, seq: u64) -> UiQueued {
    UiQueued {
        event: QueuedEvent::Ui(event),
        stamp: None,
        seq,
        gadget: false,
    }
}

fn messages(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn a_view_answer_that_is_an_error_is_the_views_answer_and_a_failed_operation() {
    let (_runtime, instance, collector) = enabled(MINIMAL);

    let opened = instance
        .ui_open(SessionId(1), &open_request("list"))
        .expect("the call does not trap");
    let updated = instance
        .ui_update(SessionId(1), &[], &HostView::default())
        .expect("the call does not trap");

    assert_eq!(opened.err(), Some("the fixture has no views".to_owned()));
    assert_eq!(updated.err(), Some("the fixture has no views".to_owned()));
    let written = messages(&collector);
    assert!(
        written
            .iter()
            .any(|line| line.starts_with("Could not open the view list")),
        "{written:?}"
    );
    assert!(
        written
            .iter()
            .any(|line| line.starts_with("Could not update a view")),
        "{written:?}"
    );
}

#[test]
fn describing_the_views_of_a_trapped_instance_fails_and_names_the_gadget() {
    let (_runtime, instance, collector) = enabled(TRAPPING_EXECUTE);
    instance
        .update(&[Queued {
            event: Event::Action("go".into()),
            stamp: None,
        }])
        .expect_err("the guest traps");

    instance
        .ui_describe()
        .expect_err("a trapped instance answers no call");
    // A turn-off drops the error of a close, so the record is all that
    // tells of a view that did not close.
    instance
        .ui_close(SessionId(1), CallClass::Teardown)
        .expect_err("a trapped instance answers no call");

    let written = messages(&collector);
    for text in [
        "Could not read the gadget's views",
        "Could not close a view",
    ] {
        assert!(
            written.iter().any(|line| line.contains(text)),
            "{written:?}"
        );
    }
}

#[test]
fn a_view_call_without_a_request_table_hears_every_event() {
    let (_runtime, instance, _collector) = enabled(VIEWS);
    instance
        .ui_open(SessionId(1), &open_request("list"))
        .expect("the call does not trap")
        .expect("the view opens");
    let events = [
        queued_ui(UiEvent::Tick("t".into()), 1),
        queued_ui(
            UiEvent::Setting {
                key: "units".into(),
                value: "metric".into(),
            },
            2,
        ),
        queued_ui(UiEvent::Query("zzz".into()), 3),
    ];

    let update = instance
        .ui_update(SessionId(1), &events, &HostView::default())
        .expect("the guest takes every event without a trap")
        .expect("the view answers");

    // The query came after the other events and reached the view all the
    // same: the list is filtered down to nothing.
    let render = update.render.expect("the changed query renders again");
    assert!(format!("{render:?}").contains("No notes"), "{render:?}");
}

#[test]
fn clearing_the_caps_drains_the_sql_handle_reps_of_the_instance() {
    let (_runtime, instance, _collector) = enabled(MINIMAL);
    instance.with_state_mut(|state| state.sql_handle_reps.extend([4, 5]));

    instance.clear_caps();

    let left = instance.with_state_mut(|state| state.sql_handle_reps.clone());
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_limit_of_whole_seconds_reads_in_seconds_and_any_other_in_milliseconds() {
    assert_eq!(describe_duration(Duration::from_secs(1)), "1 s");
    assert_eq!(describe_duration(Duration::from_secs(30)), "30 s");
    assert_eq!(describe_duration(Duration::from_millis(300)), "300 ms");
    assert_eq!(describe_duration(Duration::from_millis(1500)), "1500 ms");
}

// ---- what a call's record says ------------------------------

/// The record of the call whose target is `target`.
fn record_of(
    collector: &torchsnap_base::console::Collector,
    target: &str,
) -> std::sync::Arc<torchsnap_base::console::Record> {
    collector
        .records()
        .into_iter()
        .find(|record| record.target == target)
        .unwrap_or_else(|| panic!("no {target} record"))
}

fn field_text(record: &torchsnap_base::console::Record, name: &str) -> Option<String> {
    record
        .fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.to_string())
}

#[test]
fn a_gadget_that_lists_no_view_says_so_on_trace() {
    let (_runtime, instance, collector) = enabled(MINIMAL);
    instance.ui_describe().expect("the call does not trap");

    let record = record_of(&collector, "gadget.ui.describe");
    assert_eq!(record.level, Level::Trace);
    assert_eq!(field_text(&record, "count").as_deref(), Some("0"));
    assert_eq!(field_text(&record, "views"), None);
}

#[test]
fn the_records_of_a_view_name_it_from_its_open_to_its_close() {
    let (_runtime, instance, collector) = enabled(VIEWS);
    instance.ui_describe().expect("the call does not trap");
    instance
        .ui_open(SessionId(1), &open_request("list"))
        .expect("the call does not trap")
        .expect("the view opens");
    instance
        .ui_update(SessionId(1), &[], &HostView::default())
        .expect("the call does not trap")
        .expect("the view updates");
    instance
        .ui_close(SessionId(1), CallClass::Quick)
        .expect("the view closes");

    let described = record_of(&collector, "gadget.ui.describe");
    assert_eq!(described.level, Level::Debug);
    assert!(
        field_text(&described, "views").is_some_and(|views| views.contains("list")),
        "{:?}",
        described.fields
    );
    for target in ["gadget.ui.open", "gadget.ui.update", "gadget.ui.close"] {
        let record = record_of(&collector, target);
        assert_eq!(record.level, Level::Debug, "{target}");
        assert_eq!(
            field_text(&record, "view").as_deref(),
            Some("list"),
            "{target}"
        );
    }
}

/// A view's prefix opens it, so the record of the views names it beside the
/// view. A view without one is its name alone.
#[test]
fn the_record_of_the_views_names_the_prefix_of_each_view_that_has_one() {
    let (_runtime, instance, collector) = enabled(VIEWS);
    instance.ui_describe().expect("the call does not trap");

    let record = record_of(&collector, "gadget.ui.describe");
    assert_eq!(
        record.message,
        "Read the gadget's views: list (prefix v ), plain"
    );
    assert_eq!(field_text(&record, "count").as_deref(), Some("2"));
    assert_eq!(
        field_text(&record, "views").as_deref(),
        Some("\"list, plain\"")
    );
    assert_eq!(field_text(&record, "prefixes").as_deref(), Some("\"v \""));
}
