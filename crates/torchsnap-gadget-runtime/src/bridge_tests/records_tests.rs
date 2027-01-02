// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the console and the log file say about calls.

use super::super::*;
use super::support::*;
use crate::runtime::lane::{Event, Queued};
use torchsnap_base::console::ToValue as _;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;

/// Events for an update of the events-only gadget, one of every kind a
/// gadget lane delivers, with a URL and a secret in two of them.
fn several_events() -> Vec<Queued> {
    let event = |event| Queued { event, stamp: None };
    vec![
        event(Event::Action(
            "open https://u:pw@h.invalid/p?key=SECRET#f".into(),
        )),
        event(Event::SettingsAction("reset".into())),
        event(Event::Setting {
            key: "manual_token".into(),
            value: "abc".into(),
        }),
        event(Event::Shortcut("open-settings".into())),
        event(Event::Tick("refresh".into())),
    ]
}

const SEVERAL_EVENTS_TEXT: &str = "action open https://u:pw@h.invalid/p?key=SECRET#f, \
    settings-action reset, setting manual_token=abc, shortcut open-settings, \
    tick refresh";

// =========================================================
// Records of calls
// =========================================================

/// The error of a trap is one line, the step and the trap itself, which is
/// the `unreachable` instruction a guest panic executes. The backtrace goes
/// to the console record of the call. The panic message goes to the guest's
/// stderr and is in neither.
#[test]
fn a_trap_during_execute_gives_the_error_one_line_and_the_log_the_backtrace() {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-execute-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    let error = bridge
        .start_instance()
        .expect("instantiate")
        .update(&[act("anything")])
        .expect_err("the fixture's execute traps");

    assert_eq!(
        format!("{error:#}"),
        "call the gadget's update(): wasm trap: wasm `unreachable` instruction executed"
    );
    let failed = error
        .chain()
        .find_map(|link| link.downcast_ref::<crate::runtime::instance::GuestCallFailed>())
        .expect("the error carries the typed failure");
    assert_eq!(failed.trap(), Some(wasmtime::Trap::UnreachableCodeReached));
    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the call writes its record");
    assert_eq!(record.level, Level::Error);
    let backtrace = record
        .fields
        .iter()
        .find(|(key, _)| key == "trap")
        .map(|(_, value)| value.to_string())
        .expect("the record carries the trap");
    assert!(
        backtrace.contains("wasm backtrace") && backtrace.contains("execute"),
        "{backtrace}"
    );
}

/// The finish of a successful update is a debug record. At the level of
/// debug the file takes it, and it names the command as written.
#[test]
fn an_action_that_works_names_its_command_in_the_file_at_level_debug() {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    collector.set_file_level(Level::Debug);
    let seen: Arc<Mutex<Vec<torchsnap_base::console::FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .start_instance()
        .expect("instantiate")
        .update(&[act("secret-command")])
        .expect("the minimal gadget takes the action")
        .expect("the minimal gadget answers");

    let records = seen.lock().expect("never poisoned").clone();
    let record = records
        .iter()
        .find(|record| record.target == "gadget.update")
        .expect("the finish reaches the file at level debug");
    assert_eq!(record.level, Level::Debug);
    let events = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "events")
        .expect("the record lists its events")
        .1;
    assert_eq!(events, "\"action secret-command\"");
}

/// ADR 98: with the console off, the trap's backtrace still reaches
/// the log file, together with the events the call took.
#[test]
fn a_trap_with_the_console_off_reaches_the_file_with_its_backtrace_and_its_events() {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-execute-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    let seen: Arc<Mutex<Vec<torchsnap_base::console::FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .start_instance()
        .expect("instantiate")
        .update(&[act("secret-command")])
        .expect_err("the fixture's execute traps");

    let records = seen.lock().expect("never poisoned").clone();
    let record = records
        .iter()
        .find(|record| record.target == "gadget.update")
        .expect("the trap reaches the file mirror");
    assert_eq!(record.level, Level::Error);
    let backtrace = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "trap")
        .expect("trap")
        .1;
    assert!(backtrace.contains("wasm backtrace"), "{backtrace}");
    assert!(!backtrace.contains('\n'));
    let events = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "events")
        .expect("the record lists its events")
        .1;
    assert_eq!(events, "\"action secret-command\"");
}

/// The console shows which events a call took, in order and as written,
/// next to the count in the message.
#[test]
fn the_update_record_lists_every_event_it_took_unredacted() {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("events-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .start_instance()
        .expect("instantiate")
        .update(&several_events())
        .expect("the events-only gadget takes the events")
        .expect("the events-only gadget answers");

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the call writes its record");
    let events = record
        .fields
        .iter()
        .find(|(key, _)| key == "events")
        .map(|(_, value)| value.to_string())
        .expect("the record lists its events");
    assert_eq!(events, format!("\"{SEVERAL_EVENTS_TEXT}\""));
    assert!(
        record.message.starts_with("Handled 5 events: "),
        "{}",
        record.message
    );
}

/// A call that takes no event has nothing to list.
#[test]
fn an_update_without_events_writes_no_events_field() {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("events-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .start_instance()
        .expect("instantiate")
        .update(&[])
        .expect("the events-only gadget takes no events")
        .expect("the events-only gadget answers");

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the call writes its record");
    assert!(record.fields.iter().all(|(key, _)| key != "events"));
    assert!(
        record.message == "Ran the gadget's waiting tasks",
        "{}",
        record.message
    );
}

/// The file takes the same text, with the URL as written, on one line.
#[test]
fn the_file_copy_of_the_update_record_keeps_a_url_in_its_events() {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("events-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    collector.set_file_level(Level::Debug);
    let seen: Arc<Mutex<Vec<torchsnap_base::console::FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .start_instance()
        .expect("instantiate")
        .update(&several_events())
        .expect("the events-only gadget takes the events")
        .expect("the events-only gadget answers");

    let records = seen.lock().expect("never poisoned").clone();
    let record = records
        .iter()
        .find(|record| record.target == "gadget.update")
        .expect("the finish reaches the file at level debug");
    let events = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "events")
        .expect("the record lists its events")
        .1;
    assert_eq!(events, &format!("\"{SEVERAL_EVENTS_TEXT}\""));
}

/// The update of a start brings no event, so its record says what the
/// gadget asked for, on Trace when it asked for nothing.
#[test]
fn the_first_update_of_a_gadget_that_asks_for_nothing_is_on_trace() {
    let (bridge, collector) = collecting_bridge("events-only-gadget");

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the start writes the record of its update");
    assert_eq!(record.level, torchsnap_base::console::Level::Trace);
    assert_eq!(record.message, "Ran the gadget's first update");
    assert_eq!(
        record.fields,
        [
            (
                "subscriptions".to_owned(),
                torchsnap_base::console::Value::Int(0)
            ),
            ("effects".to_owned(), torchsnap_base::console::Value::Int(0)),
        ]
    );
    Gadget::disable(&bridge);
}

/// The query-only gadget names the action and the statistics it does not
/// know in the reason it gives, so a URL in either comes back in it.
#[test]
fn the_reason_a_gadget_gives_for_a_failure_is_recorded_without_the_secrets_of_a_url() {
    const ASKED: &str = "https://user:pw@host.test/a?key=s3cret";
    let (bridge, collector) = collecting_bridge("query-only-gadget");
    let instance = bridge.current_instance().expect("enabled");

    instance
        .update(&[act(ASKED)])
        .expect("the call does not trap")
        .expect_err("the gadget knows no such action");
    instance
        .stats(ASKED)
        .expect("the call does not trap")
        .expect_err("the gadget has no such statistics");

    for (target, reason) in [
        ("gadget.update", "unknown command https://host.test/a"),
        ("gadget.stats", "no stats for https://host.test/a"),
    ] {
        let record = record_saying(&collector, target, "Could not");
        assert!(
            record.message.ends_with(&format!(": {reason}")),
            "{}",
            record.message
        );
        let field = ("reason".to_owned(), reason.to_value());
        assert!(record.fields.contains(&field), "{:?}", record.fields);
    }
}

/// The trap of the action poisons the store, so the search fails.
#[test]
fn a_failed_search_records_the_typed_text_without_the_secrets_of_a_url() {
    use torchsnap_gadget_services::host_api::search_order::SearchOrder;
    let (bridge, collector) = collecting_bridge("trapping-calls-gadget");
    let instance = bridge.current_instance().expect("enabled");
    instance.update(&[act("trap")]).expect_err("the call traps");

    instance
        .search(
            "open https://host.test/a?key=s3cret",
            None,
            SearchOrder::of_a_first_search(),
        )
        .expect_err("the poisoned store cannot answer");

    let record = record_saying(&collector, "gadget.search", "Could not answer");
    let typed = ("query".to_owned(), "open https://host.test/a".to_value());
    assert!(record.fields.contains(&typed), "{:?}", record.fields);
}
