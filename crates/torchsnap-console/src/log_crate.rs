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
    torchsnap_base::best_effort::discard(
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
#[path = "log_crate_tests.rs"]
mod tests;
