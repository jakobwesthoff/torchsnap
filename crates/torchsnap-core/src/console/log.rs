// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The handle host code writes records through, and the operation that
//! writes one record for something that takes time (ADR 0084).

use std::fmt::Display;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::collector::Collector;
use super::record::{Level, OpId, Origin, Record, ToValue, Value};

// =========================================================
// Log
// =========================================================

/// A cheap clone of the collector's entry for host code. It carries
/// the gadget and the operation that the records it writes are about.
#[derive(Clone)]
pub struct Log {
    collector: Collector,
    gadget: Option<Arc<str>>,
    op: Option<OpId>,
}

impl Log {
    pub(super) fn new(collector: Collector) -> Self {
        Self {
            collector,
            gadget: None,
            op: None,
        }
    }

    /// One atomic load. The [`record!`](crate::record) macro asks this
    /// before it formats anything.
    pub fn enabled(&self) -> bool {
        self.collector.is_enabled()
    }

    /// A handle whose records are all about this gadget.
    pub fn for_gadget(&self, id: &str) -> Log {
        Log {
            gadget: Some(Arc::from(id)),
            ..self.clone()
        }
    }

    /// A handle whose records are all written under this operation.
    pub fn with_op(&self, op: Option<OpId>) -> Log {
        Log { op, ..self.clone() }
    }

    pub fn gadget(&self) -> Option<&str> {
        self.gadget.as_deref()
    }

    pub fn collector(&self) -> &Collector {
        &self.collector
    }

    /// Whether a record of `level` is taken: by the console while it
    /// collects, by the log file for warn and above (ADR 0101).
    pub fn wants(&self, level: Level) -> bool {
        self.collector.wants(level)
    }

    pub fn write(
        &self,
        level: Level,
        target: impl Into<String>,
        message: impl Into<String>,
        fields: Vec<(String, Value)>,
        duration: Option<Duration>,
    ) {
        if !self.wants(level) {
            return;
        }
        let target = target.into();
        let message = message.into();
        self.collector.file_feed(
            Origin::Host,
            self.gadget(),
            &target,
            level,
            &message,
            &fields,
        );
        if !self.enabled() {
            return;
        }
        let mut record = Record::new(level, Origin::Host, target, message);
        record.gadget = self.gadget.as_deref().map(str::to_owned);
        record.fields = fields;
        record.duration = duration;
        record.op = self.op;
        self.collector.push(record);
    }

    /// Start an operation. It writes exactly one record, when it ends.
    /// While the collector is off it is inert: no clock is read and no
    /// id is taken.
    pub fn op(&self, target: &'static str) -> Operation {
        if !self.enabled() {
            return Operation {
                inner: None,
                log: self.clone(),
            };
        }
        let id = self.collector.next_op_id();
        self.collector.track_operation(id, target, self.gadget());
        Operation {
            log: self.with_op(Some(id)),
            inner: Some(OperationState {
                id,
                target,
                started: Instant::now(),
                progress: Mutex::new(Progress::default()),
                ended: false,
            }),
        }
    }
}

/// Write a record through a [`Log`]. Nothing is formatted that neither the
/// console nor the log file takes.
///
/// ```ignore
/// record!(log, Info, "gadget.load", version = v, source = kind; "Loaded {id} {v}");
/// record!(log, Warn, "settings.read"; "Cannot read the settings file");
/// ```
#[macro_export]
macro_rules! record {
    ($log:expr, $level:ident, $target:expr $(, $key:ident = $value:expr)* ; $($format:tt)+) => {{
        let log: &$crate::console::Log = &$log;
        if log.wants($crate::console::Level::$level) {
            log.write(
                $crate::console::Level::$level,
                $target,
                ::std::format!($($format)+),
                ::std::vec![$((
                    ::std::stringify!($key).to_owned(),
                    $crate::console::ToValue::to_value(&$value),
                )),*],
                ::std::option::Option::None,
            );
        }
    }};
}

// =========================================================
// Operation
// =========================================================

#[derive(Default)]
struct Progress {
    fields: Vec<(String, Value)>,
    /// The step whose `try_time` returned an error, named by `fail`.
    failed_step: Option<String>,
}

struct OperationState {
    id: OpId,
    target: &'static str,
    started: Instant,
    progress: Mutex<Progress>,
    ended: bool,
}

/// Something that takes time. It collects fields while it runs and
/// writes one record at its end: Info from `finish`, Error from `fail`,
/// Warn when it is dropped without either, so an early `?` return or a
/// panic unwinding through it still leaves a record.
pub struct Operation {
    log: Log,
    inner: Option<OperationState>,
}

impl Operation {
    /// The operation's number, `None` while the collector was off at
    /// its start.
    pub fn id(&self) -> Option<OpId> {
        self.inner.as_ref().map(|state| state.id)
    }

    /// A handle that stamps this operation's id on its records.
    pub fn log(&self) -> Log {
        self.log.clone()
    }

    pub fn elapsed(&self) -> Option<Duration> {
        self.inner.as_ref().map(|state| state.started.elapsed())
    }

    fn progress(&self) -> Option<std::sync::MutexGuard<'_, Progress>> {
        self.inner.as_ref().map(|state| {
            state
                .progress
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        })
    }

    pub fn field(&self, key: &str, value: impl ToValue) {
        if let Some(mut progress) = self.progress() {
            progress.fields.push((key.to_owned(), value.to_value()));
        }
    }

    /// Run `step` and add the field `<name>=<duration>`. The order of
    /// the fields is the order of the steps.
    pub fn time<R>(&self, name: &str, step: impl FnOnce() -> R) -> R {
        if self.inner.is_none() {
            return step();
        }
        let started = Instant::now();
        let result = step();
        self.field(name, started.elapsed());
        result
    }

    /// [`time`](Self::time) for a step that can fail. When it does,
    /// `fail` names the step.
    pub fn try_time<T, E>(&self, name: &str, step: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let result = self.time(name, step);
        if result.is_err()
            && let Some(mut progress) = self.progress()
        {
            progress.failed_step = Some(name.to_owned());
        }
        result
    }

    /// End without a record, for an operation that succeeded and has
    /// nothing to report. A failure still writes one through `fail`.
    pub fn discard(mut self) {
        if let Some(state) = &mut self.inner {
            state.ended = true;
            self.log.collector.untrack_operation(state.id);
        }
    }

    pub fn finish(self, message: impl Display) {
        self.finish_at(Level::Info, message);
    }

    pub fn finish_at(mut self, level: Level, message: impl Display) {
        self.write_end(level, message.to_string());
    }

    /// End with an Error record: `<message> (<failed step>): <error
    /// chain>`, the step only when a `try_time` step failed.
    pub fn fail(mut self, message: impl Display, error: &dyn Display) {
        let step = self
            .progress()
            .and_then(|progress| progress.failed_step.clone());
        let text = match step {
            Some(step) => format!("{message} ({step}): {error:#}"),
            None => format!("{message}: {error:#}"),
        };
        self.write_end(Level::Error, text);
    }

    fn write_end(&mut self, level: Level, message: String) {
        let Some(state) = &mut self.inner else { return };
        state.ended = true;
        let fields = std::mem::take(
            &mut state
                .progress
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .fields,
        );
        self.log.collector.untrack_operation(state.id);
        self.log.write(
            level,
            state.target,
            message,
            fields,
            Some(state.started.elapsed()),
        );
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        let pending = self
            .inner
            .as_ref()
            .filter(|state| !state.ended)
            .map(|state| state.target);
        if let Some(target) = pending {
            self.write_end(Level::Warn, format!("{target} ended without a result"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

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
}
