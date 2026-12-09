// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_base::console::testing::collecting_console;
use torchsnap_base::console::{Collector, Origin};

use super::*;

fn outputs() -> (GuestOutputs, Collector) {
    let (console, collector) = collecting_console();
    (GuestOutputs::new(&console.for_gadget("hello")), collector)
}

/// The gadget's records, without the collector's own start note.
fn messages(collector: &Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.log")
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn a_line_is_a_debug_record_of_the_gadget_on_stdout_and_a_warn_record_on_stderr() {
    let (outputs, collector) = outputs();
    outputs.begin_call(Some(7));

    outputs.stdout.take(b"to out\n");
    outputs.stderr.take(b"to err\n");

    let held: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.log")
        .collect();
    assert_eq!(held.len(), 2);
    for (record, text, level) in [
        (&held[0], "to out", Level::Debug),
        (&held[1], "to err", Level::Warn),
    ] {
        assert_eq!(record.message, text);
        assert_eq!(record.level, level);
        assert_eq!(record.origin, Origin::Guest);
        assert_eq!(record.gadget.as_deref(), Some("hello"));
        assert_eq!(record.op, Some(7));
        assert_eq!(record.target, "gadget.log");
    }
}

#[test]
fn several_lines_in_one_write_and_one_line_over_several_writes_come_out_whole() {
    let (outputs, collector) = outputs();

    outputs.stdout.take(b"one\ntwo\nthr");
    outputs.stdout.take(b"ee\n");

    assert_eq!(messages(&collector), ["one", "two", "three"]);
}

#[test]
fn a_line_without_a_newline_waits_until_the_call_ends() {
    let (outputs, collector) = outputs();
    outputs.begin_call(None);

    outputs.stdout.take(b"tail");
    assert!(messages(&collector).is_empty());
    outputs.end_call();

    assert_eq!(messages(&collector), ["tail"]);
}

#[test]
fn a_line_without_a_newline_is_written_when_the_sinks_are_dropped() {
    let (outputs, collector) = outputs();

    outputs.stderr.take(b"last words");
    drop(outputs);

    assert_eq!(messages(&collector), ["last words"]);
}

#[test]
fn a_carriage_return_before_the_newline_is_not_part_of_the_line() {
    let (outputs, collector) = outputs();

    outputs.stdout.take(b"windows\r\nunix\n");

    assert_eq!(messages(&collector), ["windows", "unix"]);
}

#[test]
fn an_empty_line_writes_no_record() {
    let (outputs, collector) = outputs();

    outputs.stdout.take(b"\n\r\na\n\n");

    assert_eq!(messages(&collector), ["a"]);
}

#[test]
fn bytes_that_are_not_utf8_become_replacement_characters() {
    let (outputs, collector) = outputs();

    outputs.stdout.take(b"bad \xff\xfe byte\n");

    assert_eq!(messages(&collector), ["bad \u{fffd}\u{fffd} byte"]);
}

#[test]
fn a_line_over_the_cap_is_cut_marked_and_counted_in_the_note() {
    let (outputs, collector) = outputs();
    outputs.begin_call(None);
    let long = "x".repeat(MAX_LINE_BYTES + 500);

    outputs.stdout.take(long.as_bytes());
    outputs.stdout.take(b"\nnext\n");
    outputs.end_call();

    let held = messages(&collector);
    assert_eq!(held[0], format!("{}…", "x".repeat(MAX_LINE_BYTES)));
    assert_eq!(held[1], "next");
    assert_eq!(
        held[2],
        "stdout was cut: 0 lines and 500 bytes dropped in this call"
    );
    assert_eq!(held.len(), 3);
}

#[test]
fn lines_over_the_per_call_cap_are_dropped_and_one_note_counts_them() {
    let (outputs, collector) = outputs();
    outputs.begin_call(None);

    for i in 0..MAX_LINES_PER_CALL + 10 {
        outputs.stdout.take(format!("{i:03}\n").as_bytes());
    }
    outputs.end_call();

    let held = messages(&collector);
    assert_eq!(held.len(), MAX_LINES_PER_CALL + 1);
    assert_eq!(held[MAX_LINES_PER_CALL - 1], "255");
    assert_eq!(
        held[MAX_LINES_PER_CALL],
        "stdout was cut: 10 lines and 30 bytes dropped in this call"
    );
}

#[test]
fn bytes_over_the_per_call_cap_are_dropped_unread() {
    let (outputs, collector) = outputs();
    outputs.begin_call(None);

    outputs.stdout.take(&vec![b'a'; MAX_BYTES_PER_CALL]);
    outputs.stdout.take(b"never seen\n");
    outputs.end_call();

    let held = messages(&collector);
    assert_eq!(held.len(), 2, "the flushed head of the line and the note");
    assert_eq!(held[0], format!("{}…", "a".repeat(MAX_LINE_BYTES)));
    assert_eq!(
        held[1],
        format!(
            "stdout was cut: 0 lines and {} bytes dropped in this call",
            11 + MAX_BYTES_PER_CALL - MAX_LINE_BYTES
        )
    );
}

#[test]
fn the_caps_start_afresh_with_each_call() {
    let (outputs, collector) = outputs();
    for _ in 0..2 {
        outputs.begin_call(None);
        for _ in 0..MAX_LINES_PER_CALL {
            outputs.stdout.take(b"line\n");
        }
        outputs.end_call();
    }

    assert_eq!(messages(&collector).len(), 2 * MAX_LINES_PER_CALL);
}

#[test]
fn the_two_streams_count_their_caps_apart() {
    let (outputs, collector) = outputs();
    outputs.begin_call(None);

    for _ in 0..MAX_LINES_PER_CALL {
        outputs.stdout.take(b"out\n");
    }
    outputs.stderr.take(b"err\n");
    outputs.end_call();

    assert_eq!(messages(&collector).len(), MAX_LINES_PER_CALL + 1);
}

#[test]
fn the_unfinished_line_never_holds_more_than_the_line_cap() {
    let (outputs, _collector) = outputs();

    for _ in 0..100 {
        outputs.stdout.take(&vec![b'z'; 4096]);
    }

    assert_eq!(outputs.stdout.state().line.len(), MAX_LINE_BYTES);
}

#[test]
fn the_stream_never_waits_and_takes_a_write_through_the_wasi_trait() {
    let (outputs, collector) = outputs();
    let mut stream = outputs.stdout.p2_stream();

    let permit = stream.check_write().expect("the stream is open");
    stream
        .write(wasmtime_wasi_io::bytes::Bytes::from_static(
            b"through wasi\n",
        ))
        .expect("the write succeeds");
    stream.flush().expect("a flush never fails");

    assert!(permit > 0);
    assert_eq!(messages(&collector), ["through wasi"]);
}

#[test]
fn nothing_is_formatted_or_stored_while_the_console_is_off() {
    let console = torchsnap_base::console::testing::quiet_console();
    let outputs = GuestOutputs::new(&console.for_gadget("hello"));

    outputs.stdout.take(b"unseen\n");
    outputs.end_call();

    assert!(console.collector().records().is_empty());
}
