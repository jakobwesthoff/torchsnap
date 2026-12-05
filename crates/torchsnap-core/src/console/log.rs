// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The handle host code writes records through, and the operation that
//! writes one record for something that takes time (ADR 0084).

use std::fmt::Display;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::collector::{Collector, FileEntry};
use super::detail::Detail;
use super::file_fields::{HIDDEN_VALUE, field_cap, file_key, is_hidden};
use super::record::{Level, MAX_FIELDS, OpId, Origin, Record, ToValue, Value, cut_middle};
use super::stack::Stack;

// =========================================================
// Log
// =========================================================

/// The name of the function that captures the stack of every record this
/// module writes. A stack is text, so the app finds where the logging code
/// ends by matching this name in a frame: everything above that frame is
/// the console's own, whatever the build prints for it. The function is
/// `Log::console_log_stack_anchor`; renaming it takes this constant along,
/// which a test of each record path checks against a real capture.
pub const LOG_STACK_ANCHOR: &str = "console_log_stack_anchor";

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
    #[must_use]
    pub fn for_gadget(&self, id: &str) -> Log {
        Log {
            gadget: Some(Arc::from(id)),
            ..self.clone()
        }
    }

    /// A handle whose records are all written under this operation.
    #[must_use]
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
        let stack = self.console_log_stack_anchor(level);
        self.collector.file_feed(FileEntry {
            origin: Origin::Host,
            gadget: self.gadget(),
            target: &target,
            level,
            message: &message,
            fields: &fields,
            duration,
            stack: stack.as_ref(),
        });
        if !self.enabled() {
            return;
        }
        let mut record = Record::new(level, Origin::Host, target, message);
        record.details.extend(stack.map(Detail::stack));
        record.gadget = self.gadget.as_deref().map(str::to_owned);
        record.fields = fields;
        record.duration = duration;
        record.op = self.op;
        self.collector.push(record);
    }

    /// Start an operation. It writes exactly one record, when it ends.
    /// While the collector is off it is inert: no console id is taken and
    /// no field is kept. With a log file mirror set it is still watched,
    /// so a call that never returns leaves its "still running" line there.
    pub fn op(&self, target: &'static str) -> Operation {
        if !self.enabled() {
            return Operation {
                log: self.clone(),
                target,
                inner: None,
                cold: Mutex::new(Cold {
                    // The clock is read for a failure the file takes, not for
                    // the watch: the tracker is full under the load where a
                    // duration matters most.
                    started: self.wants(Level::Error).then(Instant::now),
                    ..Cold::default()
                }),
                watched: self.collector.watch_inert_for_file(target, self.gadget()),
                ended: false,
            };
        }
        let id = self.collector.next_op_id();
        self.collector.track_operation(id, target, self.gadget());
        Operation {
            log: self.with_op(Some(id)),
            target,
            inner: Some(OperationState {
                id,
                started: Instant::now(),
                progress: Mutex::new(Progress::default()),
            }),
            cold: Mutex::new(Cold::default()),
            watched: None,
            ended: false,
        }
    }

    /// The one function every record's stack is captured through, named by
    /// [`LOG_STACK_ANCHOR`]. It stays a frame of its own (`inline(never)`)
    /// and is not a tail call (`black_box` runs after the capture returns),
    /// so the frames above it are the console's machinery and the frames
    /// below it are the caller's code.
    #[inline(never)]
    fn console_log_stack_anchor(&self, level: Level) -> Option<Stack> {
        std::hint::black_box(self.collector.capture_stack(level, self.gadget.is_some()))
    }

    /// Writes to the log file only, never to the console: the end of an
    /// operation that began while the console was off.
    fn write_to_file(
        &self,
        level: Level,
        target: &str,
        message: &str,
        fields: &[(String, Value)],
        duration: Option<Duration>,
    ) {
        let stack = self.console_log_stack_anchor(level);
        self.collector.file_feed(FileEntry {
            origin: Origin::Host,
            gadget: self.gadget(),
            target,
            level,
            message,
            fields,
            duration,
            stack: stack.as_ref(),
        });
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
    started: Instant,
    progress: Mutex<Progress>,
}

/// What an operation keeps for the log file while the console was off at
/// its start: the failed step and the fields the file takes. No clock is
/// read and nothing is allocated until a step fails or such a field is set.
#[derive(Default)]
struct Cold {
    failed_step: Option<String>,
    fields: Vec<(String, Value)>,
    /// When the operation began, read only when the log file takes a
    /// failure of it.
    started: Option<Instant>,
}

/// Something that takes time. It collects fields while it runs and
/// writes one record at its end: Info from `finish`, Error from `fail`,
/// Warn when it is dropped without either, so an early `?` return or a
/// panic unwinding through it still leaves a record.
///
/// While the console is off the operation is inert: no clock is read and
/// no id is taken. If the log file takes the record (a warn or an error)
/// the end still writes it, to the file only, whatever the console says at
/// that moment (ADR 0101).
pub struct Operation {
    log: Log,
    target: &'static str,
    inner: Option<OperationState>,
    cold: Mutex<Cold>,
    /// The id under which an inert operation is watched for the log file.
    watched: Option<OpId>,
    ended: bool,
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

    /// Ends the watch of an inert operation. Safe to call twice.
    fn unwatch(&mut self) {
        if let Some(id) = self.watched.take() {
            self.log.collector.untrack_operation(id);
        }
    }

    fn cold(&self) -> std::sync::MutexGuard<'_, Cold> {
        self.cold.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn field(&self, key: &str, value: impl ToValue) {
        if let Some(mut progress) = self.progress() {
            progress.fields.push((key.to_owned(), value.to_value()));
        } else if self.log.wants(Level::Error) {
            let mut cold = self.cold();
            if cold.fields.len() < MAX_FIELDS {
                cold.fields.push((key.to_owned(), cold_value(key, &value)));
            }
        }
    }

    /// Run `step` and add the field `<name>=<duration>`. The order of
    /// the fields is the order of the steps.
    pub fn time<R>(&self, name: &str, step: impl FnOnce() -> R) -> R {
        if self.inner.is_none() && self.cold().started.is_none() {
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
        if result.is_err() {
            if let Some(mut progress) = self.progress() {
                progress.failed_step = Some(name.to_owned());
            } else if self.log.wants(Level::Error) {
                self.cold().failed_step = Some(name.to_owned());
            }
        }
        result
    }

    /// End without a record, for an operation that succeeded and has
    /// nothing to report. A failure still writes one through `fail`.
    pub fn discard(mut self) {
        self.ended = true;
        self.unwatch();
        if let Some(state) = &self.inner {
            self.log.collector.untrack_operation(state.id);
        }
    }

    pub fn finish(self, message: impl Display) {
        self.finish_at(Level::Info, message);
    }

    pub fn finish_at(mut self, level: Level, message: impl Display) {
        if self.inner.is_none() && !self.log.wants(level) {
            self.ended = true;
            return;
        }
        self.write_end(level, message.to_string());
    }

    /// End with an Error record: `<message> (<failed step>): <error
    /// chain>`, the step only when a `try_time` step failed.
    pub fn fail(mut self, message: impl Display, error: &dyn Display) {
        if self.inner.is_none() && !self.log.wants(Level::Error) {
            self.ended = true;
            return;
        }
        let step = match self.progress() {
            Some(progress) => progress.failed_step.clone(),
            None => self.cold().failed_step.clone(),
        };
        let text = match step {
            Some(step) => format!("{message} ({step}): {error:#}"),
            None => format!("{message}: {error:#}"),
        };
        self.write_end(Level::Error, text);
    }

    /// Writes the end record. A live operation writes the whole record
    /// through the handle, which feeds the console if it still collects
    /// and the file. An inert one writes to the file only.
    fn write_end(&mut self, level: Level, message: String) {
        self.ended = true;
        // Before the end line, so the watchdog cannot report a call that
        // has already ended.
        self.unwatch();
        match &self.inner {
            Some(state) => {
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
                    self.target,
                    message,
                    fields,
                    Some(state.started.elapsed()),
                );
            }
            None => {
                let (fields, started) = {
                    let mut cold = self.cold();
                    (std::mem::take(&mut cold.fields), cold.started)
                };
                self.log.write_to_file(
                    level,
                    self.target,
                    &message,
                    &fields,
                    started.map(|started| started.elapsed()),
                );
            }
        }
    }
}

/// A field of an operation that began while the console was off. It is
/// kept for the log file only if the operation fails, so nothing is held
/// that the file would not show: the text of a hidden field is never read,
/// and a long text is cut now rather than when it is written.
fn cold_value(key: &str, value: &impl ToValue) -> Value {
    if is_hidden(key) {
        return Value::Text(HIDDEN_VALUE.to_owned());
    }
    match value.to_value() {
        Value::Text(text) => Value::Text(cut_middle(text, field_cap(Origin::Host, &file_key(key)))),
        other => other,
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        self.unwatch();
        if self.ended {
            return;
        }
        if self.inner.is_some() || self.log.wants(Level::Warn) {
            let target = self.target;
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

    // ---- operations and the log file -------------------------------

    use super::super::collector::FileRecord;
    use super::super::stack::serial;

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
                ("query", "<hidden>"),
                ("trap", "\"wasm backtrace: frame 1\""),
                ("count", "3"),
            ]
        );
        assert_eq!(fields[3].0, "compile", "the timed step is a field");
        assert!(fields[3].1.ends_with("s"), "{fields:?}");
        assert!(records[0].duration.is_some(), "the operation was timed");
        assert!(!format!("{records:?}").contains("secret-query"));
        assert!(!collector.holds_buffer());
    }

    #[test]
    fn an_inert_operation_never_holds_the_text_of_a_hidden_field() {
        struct Typed;
        impl ToValue for Typed {
            fn to_value(&self) -> Value {
                panic!("the text of a hidden field is never read");
            }
        }
        let (collector, _seen) = file_mirrored(false);
        let op = collector.log().op("gadget.search");

        op.field("query", Typed);

        assert_eq!(
            op.cold().fields,
            [("query".to_owned(), Value::Text("<hidden>".into()))]
        );
    }

    #[test]
    fn an_inert_operation_holds_sixteen_fields_and_cuts_a_long_text_when_it_is_set() {
        let (collector, _seen) = file_mirrored(false);
        let op = collector.log().op("gadget.search");

        for n in 0..1000 {
            op.field(&format!("k{n}"), "x".repeat(10_000_000 / 1000));
        }
        op.field("trap", "y".repeat(10_000_000));

        let cold = op.cold();
        assert_eq!(cold.fields.len(), 16);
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
                ("query".to_owned(), "<hidden>".to_owned()),
                ("trap".to_owned(), "backtrace".to_owned())
            ]
        );
        assert!(!format!("{records:?}").contains("secret-query"));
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
            1,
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
        let _serial = serial();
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
        let _serial = serial();
        let collector = on();
        collector.log().op("t.fail").fail("failed", &"cause");

        assert_anchored_above(
            &stack_text_of(&last(&collector)),
            "a_failed_operation_goes_through_the_named_anchor",
        );
    }

    #[test]
    fn a_finished_operation_goes_through_the_named_anchor() {
        let _serial = serial();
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
        let _serial = serial();
        let collector = on();
        drop(collector.log().op("t.drop"));

        assert_anchored_above(
            &stack_text_of(&last(&collector)),
            "a_dropped_operation_goes_through_the_named_anchor",
        );
    }

    #[test]
    fn a_file_only_record_goes_through_the_named_anchor() {
        let _serial = serial();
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
}
