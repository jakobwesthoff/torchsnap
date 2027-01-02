// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use super::*;
use crate::console::thread::ThreadKind;

fn on() -> Collector {
    Collector::new(true)
}

fn last(collector: &Collector) -> Arc<Record> {
    collector.records().pop().expect("a record")
}

fn after_note(collector: &Collector) -> Vec<Arc<Record>> {
    collector.records().into_iter().skip(1).collect()
}

// ---- the handle and the macro --------------------------------

#[test]
fn the_macro_formats_nothing_while_the_collector_is_off() {
    struct Counts<'a>(&'a Cell<u32>);
    impl Display for Counts<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.set(self.0.get() + 1);
            f.write_str("formatted")
        }
    }
    let formatted = Cell::new(0);
    let collector = Collector::new(false);
    let log = collector.log();
    record!(log, Info, "t", n = 1; "{}", Counts(&formatted));
    assert_eq!(formatted.get(), 0);
    assert_eq!(collector.len(), 0);

    collector.set_enabled(true);
    record!(log, Info, "t", n = 1; "{}", Counts(&formatted));
    assert_eq!(formatted.get(), 1);
}

#[test]
fn the_macro_writes_typed_fields_in_order_with_the_target_and_level() {
    let collector = on();
    let log = collector.log().for_gadget("hello-world");
    let version = "0.2.0";
    record!(log, Warn, "gadget.load", version = version, count = 3u32, ok = true, took = Duration::from_millis(2); "Loaded {}", "hello-world");
    let record = last(&collector);
    assert_eq!(record.level, Level::Warn);
    assert_eq!(record.target, "gadget.load");
    assert_eq!(record.message, "Loaded hello-world");
    assert_eq!(record.origin, Origin::Host);
    assert_eq!(record.gadget.as_deref(), Some("hello-world"));
    assert_eq!(
        record.fields,
        vec![
            ("version".into(), Value::Text("0.2.0".into())),
            ("count".into(), Value::Int(3)),
            ("ok".into(), Value::Flag(true)),
            ("took".into(), Value::Duration(Duration::from_millis(2))),
        ]
    );
}

#[test]
fn the_macro_without_fields_takes_a_bare_semicolon() {
    let collector = on();
    let log = collector.log();
    record!(log, Error, "t"; "plain {}", 1);
    assert_eq!(last(&collector).message, "plain 1");
}

#[test]
fn a_handle_without_a_gadget_writes_records_about_no_gadget() {
    let collector = on();
    collector.log().write(Level::Info, "t", "m", vec![], None);
    assert_eq!(last(&collector).gadget, None);
}

// ---- operations ----------------------------------------------

#[test]
fn an_operation_while_off_is_inert_and_writes_nothing() {
    let collector = Collector::new(false);
    let op = collector.log().op("gadget.enable");
    assert_eq!(op.id(), None);
    let value = op.time("step", || 41 + 1);
    assert_eq!(value, 42);
    op.field("n", 1);
    op.finish("done");
    assert_eq!(collector.len(), 0);
    assert!(collector.open_operation_count() == 0);
}

#[test]
fn finish_writes_one_info_record_with_duration_fields_gadget_and_op() {
    let collector = on();
    let log = collector.log().for_gadget("hello-world");
    let op = log.op("gadget.enable");
    let id = op.id().expect("on");
    op.time("instantiate", || ());
    op.field("tasks", 2);
    op.finish(format_args!("Enabled {}", "hello-world"));
    let records = after_note(&collector);
    assert_eq!(records.len(), 1, "exactly one record");
    let record = &records[0];
    assert_eq!(record.level, Level::Info);
    assert_eq!(record.target, "gadget.enable");
    assert_eq!(record.message, "Enabled hello-world");
    assert_eq!(record.op, Some(id));
    assert_eq!(record.gadget.as_deref(), Some("hello-world"));
    assert!(record.duration.is_some());
    assert_eq!(record.fields[0].0, "instantiate");
    assert!(matches!(record.fields[0].1, Value::Duration(_)));
    assert_eq!(record.fields[1], ("tasks".into(), Value::Int(2)));
}

#[test]
fn fail_writes_one_error_with_the_chain_and_names_the_failed_step() {
    let collector = on();
    let op = collector.log().for_gadget("zerotier").op("gadget.load");
    let outcome: Result<(), anyhow::Error> = op.try_time("compile", || {
        Err(anyhow::anyhow!("bad magic").context("compiling the component"))
    });
    let error = outcome.expect_err("the step failed");
    op.fail("zerotier could not be loaded", &error);
    let records = after_note(&collector);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].level, Level::Error);
    assert_eq!(
        records[0].message,
        "zerotier could not be loaded (compile): compiling the component: bad magic"
    );
    assert!(records[0].fields.iter().any(|(key, _)| key == "compile"));
}

#[test]
fn fail_without_a_failed_step_names_none() {
    let collector = on();
    let op = collector.log().op("gadget.disable");
    op.fail("could not disable", &"boom");
    assert_eq!(last(&collector).message, "could not disable: boom");
}

#[test]
fn an_operation_dropped_by_an_early_return_writes_one_warn_record() {
    fn work(log: &Log) -> Result<(), &'static str> {
        let op = log.op("gadget.entries");
        op.field("count", 5);
        Err("early return")?;
        op.finish("never reached");
        Ok(())
    }
    let collector = on();
    assert!(work(&collector.log()).is_err());
    let records = after_note(&collector);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].level, Level::Warn);
    assert_eq!(records[0].message, "gadget.entries ended without a result");
    assert_eq!(records[0].fields, vec![("count".into(), Value::Int(5))]);
    assert!(records[0].duration.is_some());
}

#[test]
fn a_discarded_operation_writes_nothing_and_is_not_tracked() {
    let collector = on();
    let op = collector.log().op("gadget.search");
    op.field("query", "foo");
    op.discard();
    assert_eq!(after_note(&collector).len(), 0);
    assert_eq!(collector.open_operation_count(), 0);
}

#[test]
fn an_operation_that_finished_does_not_warn_when_dropped() {
    let collector = on();
    collector.log().op("t").finish("done");
    assert_eq!(after_note(&collector).len(), 1);
}

#[test]
fn records_written_through_the_operations_handle_carry_its_id() {
    let collector = on();
    let op = collector.log().op("gadget.enable");
    let id = op.id();
    op.log()
        .write(Level::Trace, "gadget.cap.http", "fetched", vec![], None);
    let inner = after_note(&collector);
    assert_eq!(inner[0].op, id);
    op.finish("done");
}

#[test]
fn an_operation_is_tracked_while_open_and_not_after() {
    let collector = on();
    let op = collector.log().op("gadget.task");
    assert_eq!(collector.open_operation_count(), 1);
    op.finish("done");
    assert_eq!(collector.open_operation_count(), 0);
}

#[test]
fn operation_ids_keep_counting_across_off_and_on() {
    let collector = on();
    let first = collector.log().op("a");
    let first_id = first.id().expect("on");
    first.finish("x");
    collector.set_enabled(false);
    collector.set_enabled(true);
    let second = collector.log().op("b");
    assert!(second.id().expect("on") > first_id);
    second.finish("x");
}

// ---- operations and the log file -------------------------------

use super::super::collector::FileRecord;
use torchsnap_test_support::stack_serial;

fn file_mirrored(enabled: bool) -> (Collector, Arc<Mutex<Vec<FileRecord>>>) {
    let seen: Arc<Mutex<Vec<FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    let collector = Collector::new(enabled);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock()
            .expect("a test sink is never poisoned")
            .push(record.clone());
    }));
    (collector, seen)
}

fn written(seen: &Arc<Mutex<Vec<FileRecord>>>) -> Vec<FileRecord> {
    seen.lock().expect("a test sink is never poisoned").clone()
}

#[test]
fn a_failed_inert_operation_writes_its_step_chain_fields_and_duration_to_the_file_only() {
    let (collector, seen) = file_mirrored(false);
    let op = collector.log().for_gadget("g").op("gadget.compile");
    op.field("query", "secret-query");
    op.field("trap", "wasm backtrace: frame 1");
    op.field("count", 3);
    op.try_time("compile", || Err::<(), _>("boom"))
        .expect_err("the step fails");

    op.fail("g could not be compiled", &"root cause");

    let records = written(&seen);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].level, Level::Error);
    assert_eq!(records[0].target, "gadget.compile");
    assert_eq!(records[0].gadget.as_deref(), Some("g"));
    assert_eq!(
        records[0].message,
        "g could not be compiled (compile): root cause"
    );
    let fields: Vec<_> = records[0]
        .fields
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        fields[..3],
        [
            ("query", "secret-query"),
            ("trap", "\"wasm backtrace: frame 1\""),
            ("count", "3"),
        ]
    );
    assert_eq!(fields[3].0, "compile", "the timed step is a field");
    assert!(fields[3].1.ends_with("s"), "{fields:?}");
    assert!(records[0].duration.is_some(), "the operation was timed");
    assert!(!collector.holds_buffer());
}

#[test]
fn an_inert_operation_holds_the_text_of_a_query_field() {
    let (collector, _seen) = file_mirrored(false);
    let op = collector.log().op("gadget.search");

    op.field("query", "typed");

    assert_eq!(
        op.cold().fields,
        [("query".to_owned(), Value::Text("typed".into()))]
    );
}

#[test]
fn an_inert_operation_holds_every_field_and_cuts_a_long_text_when_it_is_set() {
    let (collector, _seen) = file_mirrored(false);
    let op = collector.log().op("gadget.search");

    for n in 0..1000 {
        op.field(&format!("k{n}"), "x".repeat(10_000_000 / 1000));
    }
    op.field("trap", "y".repeat(10_000_000));

    let cold = op.cold();
    assert_eq!(cold.fields.len(), 1001);
    let Value::Text(first) = &cold.fields[0].1 else {
        panic!("a text field");
    };
    assert!(first.len() <= 512, "{}", first.len());
}

#[test]
fn a_long_trap_of_an_inert_operation_keeps_the_host_cap() {
    let (collector, _seen) = file_mirrored(false);
    let op = collector.log().op("gadget.compile");

    op.field("trap", "y".repeat(10_000_000));

    let cold = op.cold();
    let Value::Text(trap) = &cold.fields[0].1 else {
        panic!("a text field");
    };
    assert!(trap.len() > 512 && trap.len() <= 4096, "{}", trap.len());
}

#[test]
fn the_failure_of_an_inert_operation_has_a_duration_even_when_the_tracker_is_full() {
    let (collector, seen) = file_mirrored(false);
    let log = collector.log();
    let held: Vec<_> = (0..400).map(|_| log.op("gadget.search")).collect();

    let op = log.op("gadget.enable");
    op.fail("failed", &"why");

    let records = written(&seen);
    let last = records.last().expect("the failure is written");
    assert_eq!(last.target, "gadget.enable");
    assert!(last.duration.is_some(), "{last:?}");
    drop(held);
}

#[test]
fn an_info_end_of_an_inert_operation_reaches_the_file_at_level_info_with_its_fields() {
    let (collector, seen) = file_mirrored(false);
    collector.set_file_level(Level::Info);
    let log = collector.log();

    let op = log.op("gadget.search");
    op.field("count", 3);
    op.finish("found");
    log.op("gadget.search").discard();
    log.op("gadget.search").finish_at(Level::Debug, "below");

    let records = written(&seen);
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].message, "found");
    assert_eq!(records[0].fields, [("count".to_owned(), "3".to_owned())]);
    assert!(records[0].duration.is_some());
}

#[test]
fn a_warn_end_of_an_inert_operation_reaches_the_file_but_info_and_discard_do_not() {
    let (collector, seen) = file_mirrored(false);
    let log = collector.log();

    for _ in 0..1000 {
        log.op("gadget.search").finish("x");
        log.op("gadget.search").discard();
        log.op("gadget.search").finish_at(Level::Debug, "x");
    }
    assert!(written(&seen).is_empty());

    log.op("gadget.enable").finish_at(Level::Warn, "slow");
    assert_eq!(written(&seen).len(), 1);
}

#[test]
fn an_inert_operation_dropped_without_an_end_warns_once_and_a_failed_one_does_not() {
    let (collector, seen) = file_mirrored(false);
    let log = collector.log();

    drop(log.op("gadget.entries"));
    assert_eq!(written(&seen).len(), 1);
    assert_eq!(written(&seen)[0].level, Level::Warn);
    assert_eq!(
        written(&seen)[0].message,
        "gadget.entries ended without a result"
    );

    log.op("gadget.entries").fail("failed", &"why");
    assert_eq!(written(&seen).len(), 2, "no extra drop warn after a fail");
}

#[test]
fn an_operation_started_while_off_ends_in_the_file_only_when_the_console_comes_on() {
    let (collector, seen) = file_mirrored(false);
    let op = collector.log().op("gadget.enable");

    collector.set_enabled(true);
    op.fail("failed", &"why");

    assert_eq!(written(&seen).len(), 1);
    assert!(
        collector
            .records()
            .iter()
            .all(|r| r.target != "gadget.enable"),
        "the ring gets no record of an operation it did not track"
    );
}

#[test]
fn an_operation_started_while_on_still_reaches_the_file_when_the_console_goes_off() {
    let (collector, seen) = file_mirrored(true);
    let op = collector.log().op("gadget.execute");
    op.field("query", "secret-query");
    op.field("trap", "backtrace");

    collector.set_enabled(false);
    op.fail("failed", &"why");

    let records = written(&seen);
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].fields,
        [
            ("query".to_owned(), "secret-query".to_owned()),
            ("trap".to_owned(), "backtrace".to_owned()),
            ("reason".to_owned(), "why".to_owned())
        ]
    );
    assert!(records[0].duration.is_some(), "a live operation is timed");
}

#[test]
fn an_operation_with_the_console_on_writes_one_ring_record_and_one_file_record() {
    let (collector, seen) = file_mirrored(true);
    let op = collector.log().op("gadget.execute");
    op.field("query", "q");

    op.fail("failed", &"why");

    assert_eq!(written(&seen).len(), 1);
    assert_eq!(
        last(&collector).fields.len(),
        2,
        "the ring keeps every field"
    );
}

// ---- the anchor of a record's stack ----------------------------

/// The frame of the anchor lies above the frame of the code that wrote
/// the record: the console's frames end at the anchor.
fn assert_anchored_above(stack_text: &str, caller: &str) {
    let anchor = stack_text
        .find(LOG_STACK_ANCHOR)
        .unwrap_or_else(|| panic!("no {LOG_STACK_ANCHOR} frame in the stack: {stack_text}"));
    let caller_at = stack_text
        .find(caller)
        .unwrap_or_else(|| panic!("no frame of {caller} in the stack: {stack_text}"));
    assert!(
        anchor < caller_at,
        "{LOG_STACK_ANCHOR} must lie above {caller}: {stack_text}"
    );
}

fn stack_text_of(record: &Record) -> String {
    record
        .details
        .iter()
        .find(|detail| detail.is_lazy())
        .expect("an error or warn record carries a stack")
        .text()
        .to_string()
}

#[test]
fn a_direct_write_goes_through_the_named_anchor() {
    let _serial = stack_serial();
    let collector = on();
    collector
        .log()
        .write(Level::Error, "t", "direct", vec![], None);

    assert_anchored_above(
        &stack_text_of(&last(&collector)),
        "a_direct_write_goes_through_the_named_anchor",
    );
}

#[test]
fn a_failed_operation_goes_through_the_named_anchor() {
    let _serial = stack_serial();
    let collector = on();
    collector.log().op("t.fail").fail("failed", &"cause");

    assert_anchored_above(
        &stack_text_of(&last(&collector)),
        "a_failed_operation_goes_through_the_named_anchor",
    );
}

#[test]
fn a_finished_operation_goes_through_the_named_anchor() {
    let _serial = stack_serial();
    let collector = on();
    collector
        .log()
        .op("t.finish")
        .finish_at(Level::Warn, "finished with a warning");

    assert_anchored_above(
        &stack_text_of(&last(&collector)),
        "a_finished_operation_goes_through_the_named_anchor",
    );
}

#[test]
fn a_dropped_operation_goes_through_the_named_anchor() {
    let _serial = stack_serial();
    let collector = on();
    drop(collector.log().op("t.drop"));

    assert_anchored_above(
        &stack_text_of(&last(&collector)),
        "a_dropped_operation_goes_through_the_named_anchor",
    );
}

#[test]
fn a_file_only_record_goes_through_the_named_anchor() {
    let _serial = stack_serial();
    // The console is off, so the operation is inert and writes through
    // `write_to_file`, a different path than `write`.
    let (collector, seen) = file_mirrored(false);
    collector.log().op("t.file").fail("failed", &"cause");

    let records = written(&seen);
    let stack = records[0].stack.as_ref().expect("an error carries a stack");
    assert_anchored_above(
        &stack.text(),
        "a_file_only_record_goes_through_the_named_anchor",
    );
}

// ---- threads ---------------------------------------------------

fn request(id: u64) -> ThreadKey {
    ThreadKey::new(ThreadKind::Request, id)
}

fn session(id: u64) -> ThreadKey {
    ThreadKey::new(ThreadKind::Session, id)
}

#[test]
fn every_record_of_a_handle_with_a_thread_is_in_it() {
    let collector = on();
    let log = collector.log().with_thread(request(12));

    log.write(Level::Info, "t", "one", vec![], None);
    record!(log, Info, "t"; "two");

    let records = after_note(&collector);
    assert_eq!(records.len(), 2);
    assert!(records.iter().all(|record| record.threads == [request(12)]));
}

#[test]
fn a_handle_can_be_in_several_threads_and_a_repeated_one_counts_once() {
    let collector = on();
    let log = collector
        .log()
        .with_thread(request(12))
        .with_thread(session(3))
        .with_thread(request(12));

    log.write(Level::Info, "t", "m", vec![], None);

    assert_eq!(last(&collector).threads, [request(12), session(3)]);
}

#[test]
fn a_thread_belongs_to_the_new_handle_and_not_to_the_one_it_came_from() {
    let collector = on();
    let log = collector.log();
    let threaded = log.with_thread(request(12));

    log.write(Level::Info, "t", "plain", vec![], None);
    threaded.write(Level::Info, "t", "threaded", vec![], None);

    let records = after_note(&collector);
    assert_eq!(records[0].threads, []);
    assert_eq!(records[1].threads, [request(12)]);
}

#[test]
fn a_gadget_a_thread_and_an_operation_combine_on_one_handle() {
    let collector = on();
    let log = collector
        .log()
        .for_gadget("g")
        .with_thread(request(12))
        .with_op(Some(7));

    log.write(Level::Info, "t", "m", vec![], None);

    let record = last(&collector);
    assert_eq!(record.gadget.as_deref(), Some("g"));
    assert_eq!(record.op, Some(7));
    assert_eq!(record.threads, [request(12)]);
}

#[test]
fn the_end_record_of_an_operation_started_on_a_threaded_handle_is_in_the_thread() {
    let collector = on();
    let op = collector.log().with_thread(request(12)).op("gadget.update");

    op.finish("done");

    assert_eq!(last(&collector).threads, [request(12)]);
}

#[test]
fn an_operation_can_join_threads_for_its_end_record() {
    let collector = on();
    let op = collector
        .log()
        .with_thread(request(12))
        .op("gadget.update")
        .with_thread(session(3));
    let handle = op.log();

    op.fail("failed", &"why");
    handle.write(Level::Info, "t", "after", vec![], None);

    let records = after_note(&collector);
    assert_eq!(records[0].level, Level::Error);
    assert_eq!(records[0].threads, [request(12), session(3)]);
    assert_eq!(records[1].threads, [request(12), session(3)]);
}

#[test]
fn an_operation_dropped_without_an_end_still_writes_its_threads() {
    let collector = on();
    drop(collector.log().op("gadget.update").with_thread(request(12)));

    assert_eq!(last(&collector).threads, [request(12)]);
}

#[test]
fn an_operation_joins_a_thread_through_a_shared_reference_and_a_repeat_counts_once() {
    let collector = on();
    let op = collector.log().with_thread(request(12)).op("gadget.update");
    let borrowed = &op;

    borrowed.add_thread(session(3));
    borrowed.add_thread(request(13));
    borrowed.add_thread(session(3));
    borrowed.add_thread(request(12));
    op.finish("done");

    assert_eq!(
        last(&collector).threads,
        [request(12), session(3), request(13)]
    );
}

#[test]
fn a_thread_added_to_an_operation_reaches_the_file_when_the_console_is_off() {
    let (collector, seen) = file_mirrored(false);
    let op = collector.log().op("gadget.update");

    op.add_thread(request(12));
    op.fail("failed", &"why");

    let fields = written(&seen)[0].fields.clone();
    assert!(
        fields.contains(&("thread".to_owned(), "request:12".to_owned())),
        "{fields:?}"
    );
}

#[test]
fn a_thread_added_to_an_operation_is_written_when_it_is_dropped_without_an_end() {
    let collector = on();
    let op = collector.log().op("gadget.update");

    op.add_thread(request(12));
    drop(op);

    assert_eq!(last(&collector).threads, [request(12)]);
}

#[test]
fn the_threads_of_a_record_reach_the_file_as_one_field_after_the_others() {
    let (collector, seen) = file_mirrored(true);
    let log = collector
        .log()
        .with_thread(request(12))
        .with_thread(session(3));

    log.write(
        Level::Warn,
        "t",
        "m",
        vec![("n".to_owned(), Value::Int(1))],
        None,
    );

    assert_eq!(
        written(&seen)[0].fields,
        [
            ("n".to_owned(), "1".to_owned()),
            ("thread".to_owned(), "request:12,session:3".to_owned()),
        ]
    );
}

#[test]
fn a_record_in_no_thread_has_no_thread_field_in_the_file() {
    let (collector, seen) = file_mirrored(true);

    collector.log().write(Level::Warn, "t", "m", vec![], None);

    assert_eq!(written(&seen)[0].fields, []);
}

#[test]
fn an_inert_operation_writes_its_threads_to_the_file() {
    let (collector, seen) = file_mirrored(false);
    let op = collector
        .log()
        .with_thread(request(12))
        .op("gadget.compile")
        .with_thread(session(3));

    op.fail("failed", &"why");

    assert_eq!(
        written(&seen)[0].fields,
        [
            ("reason".to_owned(), "why".to_owned()),
            ("thread".to_owned(), "request:12,session:3".to_owned())
        ]
    );
    assert!(!collector.holds_buffer());
}
