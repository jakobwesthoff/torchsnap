// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The entry for records that come in through the `log` crate: the app,
//! ui and platform crates and the code of core outside the gadget
//! runtime (ADR 0084). The app's logger calls
//! [`Collector::record_log`].

use std::cell::Cell;

use log::kv::{Key, Value as KvValue, VisitSource};

use super::collector::Collector;
use super::detail::Detail;
use super::record::{Level, Origin, Record, Value};
use super::stack::Stack;

/// The key-value that names the gadget a `log` record is about:
/// `log::warn!(gadget = id.as_str(); "icon extraction failed")`.
/// [`Collector::record_log`] is its only reader.
pub const GADGET_KEY: &str = "gadget";

thread_local! {
    /// Set while this thread is inside `record_log`.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Clears the flag when `record_log` returns, also by unwinding.
struct Inside;

impl Inside {
    fn enter() -> Option<Self> {
        INSIDE.with(|flag| {
            if flag.replace(true) {
                None
            } else {
                Some(Inside)
            }
        })
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        INSIDE.with(|flag| flag.set(false));
    }
}

struct Fields {
    gadget: Option<String>,
    fields: Vec<(String, Value)>,
}

impl<'kvs> VisitSource<'kvs> for Fields {
    fn visit_pair(&mut self, key: Key<'kvs>, value: KvValue<'kvs>) -> Result<(), log::kv::Error> {
        if key.as_str() == GADGET_KEY {
            self.gadget = Some(value.to_string());
            return Ok(());
        }
        let value = if let Some(flag) = value.to_bool() {
            Value::Flag(flag)
        } else if let Some(n) = value.to_i64() {
            Value::Int(n)
        } else if let Some(n) = value.to_u64() {
            Value::Text(n.to_string())
        } else if let Some(x) = value.to_f64() {
            Value::Float(x)
        } else {
            Value::Text(value.to_string())
        };
        self.fields.push((key.as_str().to_owned(), value));
        Ok(())
    }
}

fn level(level: log::Level) -> Level {
    match level {
        log::Level::Trace => Level::Trace,
        log::Level::Debug => Level::Debug,
        log::Level::Info => Level::Info,
        log::Level::Warn => Level::Warn,
        log::Level::Error => Level::Error,
    }
}

/// The gadget a `log` record is about ([`GADGET_KEY`]) and its other
/// key-values as fields, the way the console takes them. The app's log
/// file line is built from the same pairs.
pub fn record_key_values(record: &log::Record<'_>) -> (Option<String>, Vec<(String, Value)>) {
    let mut kv = Fields {
        gadget: None,
        fields: Vec::new(),
    };
    // A key-value source that fails to visit leaves the pairs it got to.
    crate::best_effort::discard(
        record.key_values().visit(&mut kv),
        "a key-value source that fails to visit leaves the pairs it got",
    );
    (kv.gadget, kv.fields)
}

impl Collector {
    /// Store a record of the `log` crate. Level and target map over,
    /// the arguments are formatted and the key-values become fields.
    ///
    /// A `log` call made by a thread that is already inside this
    /// function is dropped. A dependency that logs while a record is
    /// being stored would otherwise wait for the lock its own thread
    /// holds.
    pub fn record_log(&self, record: &log::Record<'_>) {
        self.record_log_with_stack(record, None);
    }

    /// [`record_log`](Self::record_log) for a record whose writer captured
    /// the stack it was written from.
    pub fn record_log_with_stack(&self, record: &log::Record<'_>, stack: Option<Stack>) {
        if !self.is_enabled() {
            return;
        }
        let Some(_inside) = Inside::enter() else {
            return;
        };
        let (gadget, fields) = record_key_values(record);

        let mut stored = Record::new(
            level(record.level()),
            Origin::Host,
            record.target(),
            record.args().to_string(),
        );
        stored.gadget = gadget;
        stored.fields = fields;
        stored.details.extend(stack.map(Detail::stack));
        self.push(stored);
    }
}

#[cfg(test)]
mod tests {
    use std::fmt;
    use std::sync::Arc;

    use super::*;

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
}
