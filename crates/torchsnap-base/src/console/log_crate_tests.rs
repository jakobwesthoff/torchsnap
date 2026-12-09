// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fmt;
use std::sync::Arc;

use super::*;
use crate::console::thread::ThreadKind;

fn write(
    collector: &Collector,
    level: log::Level,
    target: &str,
    args: fmt::Arguments<'_>,
    pairs: &dyn log::kv::Source,
) {
    let record = log::Record::builder()
        .level(level)
        .target(target)
        .args(args)
        .key_values(pairs)
        .build();
    collector.record_log(&record);
}

fn no_pairs() -> &'static [(&'static str, KvValue<'static>)] {
    &[]
}

fn say(collector: &Collector, args: fmt::Arguments<'_>) {
    write(collector, log::Level::Info, "t", args, &no_pairs());
}

fn last(collector: &Collector) -> Arc<Record> {
    collector.records().pop().expect("a record")
}

#[test]
fn a_log_record_maps_level_target_and_message() {
    let collector = Collector::new(true);
    write(
        &collector,
        log::Level::Warn,
        "torchsnap_app::tray",
        format_args!("icon {} failed", 7),
        &no_pairs(),
    );
    let record = last(&collector);
    assert_eq!(record.level, Level::Warn);
    assert_eq!(record.target, "torchsnap_app::tray");
    assert_eq!(record.message, "icon 7 failed");
    assert_eq!(record.origin, Origin::Host);
    assert_eq!(record.gadget, None);
}

#[test]
fn the_gadget_key_sets_the_gadget_and_other_pairs_become_typed_fields() {
    let collector = Collector::new(true);
    let pairs: [(&str, KvValue<'_>); 4] = [
        ("gadget", KvValue::from("x")),
        ("count", KvValue::from(3i64)),
        ("ok", KvValue::from(true)),
        ("path", KvValue::from("/tmp/a")),
    ];
    write(
        &collector,
        log::Level::Warn,
        "t",
        format_args!("m"),
        &pairs.as_slice(),
    );
    let record = last(&collector);
    assert_eq!(record.gadget.as_deref(), Some("x"));
    assert_eq!(
        record.fields,
        vec![
            ("count".into(), Value::Int(3)),
            ("ok".into(), Value::Flag(true)),
            ("path".into(), Value::Text("/tmp/a".into())),
        ]
    );
}

#[test]
fn nothing_is_formatted_or_stored_while_the_collector_is_off() {
    struct Panics;
    impl fmt::Display for Panics {
        fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
            panic!("formatted while off")
        }
    }
    let collector = Collector::new(false);
    say(&collector, format_args!("{}", Panics));
    assert_eq!(collector.len(), 0);
}

#[test]
fn a_log_call_made_while_a_record_is_being_formatted_is_discarded_without_blocking() {
    struct LogsWhileFormatting<'a>(&'a Collector);
    impl fmt::Display for LogsWhileFormatting<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            say(self.0, format_args!("nested"));
            f.write_str("outer")
        }
    }
    let collector = Collector::new(true);
    say(
        &collector,
        format_args!("{}", LogsWhileFormatting(&collector)),
    );
    let messages: Vec<_> = collector
        .records()
        .iter()
        .map(|r| r.message.clone())
        .collect();
    assert!(messages.contains(&"outer".to_string()));
    assert!(!messages.contains(&"nested".to_string()));
}

#[test]
fn the_guard_lets_the_next_call_through_after_one_returns() {
    let collector = Collector::new(true);
    say(&collector, format_args!("one"));
    say(&collector, format_args!("two"));
    assert_eq!(collector.len(), 3, "the note and both records");
}

// ---- threads ---------------------------------------------------

fn request(id: u64) -> ThreadKey {
    ThreadKey::new(ThreadKind::Request, id)
}

fn with_pairs(pairs: &[(&'static str, &'static str)]) -> Arc<Record> {
    let collector = Collector::new(true);
    let pairs: Vec<(&str, KvValue<'_>)> = pairs
        .iter()
        .map(|(key, value)| (*key, KvValue::from(*value)))
        .collect();
    write(
        &collector,
        log::Level::Warn,
        "t",
        format_args!("m"),
        &pairs.as_slice(),
    );
    last(&collector)
}

#[test]
fn the_thread_key_value_puts_the_record_in_that_thread_and_is_no_field() {
    let record = with_pairs(&[("thread", "install:abc"), ("n", "x")]);

    assert_eq!(record.threads, [ThreadKey::new(ThreadKind::Install, "abc")]);
    assert_eq!(record.fields, [("n".into(), Value::Text("x".into()))]);
}

#[test]
fn a_comma_separated_value_puts_the_record_in_every_thread_of_it() {
    let record = with_pairs(&[("thread", "request:12,session:3")]);

    assert_eq!(
        record.threads,
        [request(12), ThreadKey::new(ThreadKind::Session, 3)]
    );
    assert_eq!(record.fields, []);
}

#[test]
fn a_repeated_key_puts_the_record_in_every_thread_and_each_one_once() {
    let record = with_pairs(&[
        ("thread", "request:12"),
        ("thread", "session:3"),
        ("thread", "request:12"),
    ]);

    assert_eq!(
        record.threads,
        [request(12), ThreadKey::new(ThreadKind::Session, 3)]
    );
    assert_eq!(record.fields, []);
}

#[test]
fn the_thread_gadget_and_fields_of_one_record_are_taken_together() {
    let record = with_pairs(&[
        ("gadget", "x"),
        ("thread", "request:12"),
        ("path", "/tmp/a"),
    ]);

    assert_eq!(record.gadget.as_deref(), Some("x"));
    assert_eq!(record.threads, [request(12)]);
    assert_eq!(
        record.fields,
        [("path".into(), Value::Text("/tmp/a".into()))]
    );
}

#[test]
fn a_value_that_is_no_key_stays_an_ordinary_field() {
    for text in [
        "banana:1",
        "request",
        "request:",
        "request:1 2",
        "plain words",
        "request:12,banana:1",
        "",
    ] {
        let record = with_pairs(&[("thread", text)]);

        assert_eq!(record.threads, [], "{text:?}");
        assert_eq!(
            record.fields,
            [("thread".into(), Value::Text(text.into()))],
            "{text:?}"
        );
    }
}

#[test]
fn a_thread_value_that_is_no_text_stays_an_ordinary_field() {
    let collector = Collector::new(true);
    let pairs: [(&str, KvValue<'_>); 1] = [("thread", KvValue::from(12i64))];
    write(
        &collector,
        log::Level::Warn,
        "t",
        format_args!("m"),
        &pairs.as_slice(),
    );

    let record = last(&collector);
    assert_eq!(record.threads, []);
    assert_eq!(record.fields, [("thread".into(), Value::Int(12))]);
}

#[test]
fn the_key_values_of_a_record_come_as_gadget_threads_and_fields() {
    let pairs: [(&str, KvValue<'_>); 3] = [
        ("gadget", KvValue::from("x")),
        ("thread", KvValue::from("request:12")),
        ("n", KvValue::from(1i64)),
    ];
    let source = pairs.as_slice();
    let record = log::Record::builder().key_values(&source).build();

    assert_eq!(
        record_key_values(&record),
        KeyValues {
            gadget: Some("x".into()),
            threads: vec![request(12)],
            fields: vec![("n".into(), Value::Int(1))],
        }
    );
}
