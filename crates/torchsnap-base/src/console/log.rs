// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The handle host code writes records through, and the operation that
//! writes one record for something that takes time (ADR 87).

use std::fmt::Display;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::collector::{Collector, FileEntry};
use super::detail::Detail;
use super::file_fields::{field_cap, file_key};
use super::record::{Level, OpId, Origin, Record, ToValue, Value, cut_middle};
use super::stack::Stack;
use super::thread::ThreadKey;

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
/// the gadget, the operation and the threads that the records it writes are
/// about.
#[derive(Clone)]
pub struct Log {
    collector: Collector,
    gadget: Option<Arc<str>>,
    op: Option<OpId>,
    threads: Arc<[ThreadKey]>,
}

impl Log {
    pub(super) fn new(collector: Collector) -> Self {
        Self {
            collector,
            gadget: None,
            op: None,
            threads: Arc::default(),
        }
    }

    /// One atomic load. The [`record!`](macro@crate::record) macro asks this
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

    /// A handle whose records are also in this thread, next to the threads
    /// this handle is in already. A thread it is in is not added twice.
    #[must_use]
    pub fn with_thread(&self, key: ThreadKey) -> Log {
        if self.threads.contains(&key) {
            return self.clone();
        }
        let threads = self.threads.iter().cloned().chain([key]).collect();
        Log {
            threads,
            ..self.clone()
        }
    }

    pub fn gadget(&self) -> Option<&str> {
        self.gadget.as_deref()
    }

    pub fn collector(&self) -> &Collector {
        &self.collector
    }

    /// Whether a record of `level` is taken: by the console while it
    /// collects, by the log file from the level of `log_file.level` up
    /// (ADR 98).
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
            threads: &self.threads,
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
        record.threads = self.threads.to_vec();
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
                later_threads: Mutex::default(),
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
            later_threads: Mutex::default(),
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
            threads: &self.threads,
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
/// record!(log, Warn, "settings.read"; "Could not read the settings file");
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
/// that moment (ADR 98).
pub struct Operation {
    log: Log,
    target: &'static str,
    inner: Option<OperationState>,
    cold: Mutex<Cold>,
    /// The id under which an inert operation is watched for the log file.
    watched: Option<OpId>,
    /// Threads added by [`Operation::add_thread`], joined to the handle's
    /// when the end record is written.
    later_threads: Mutex<Vec<ThreadKey>>,
    ended: bool,
}

impl Operation {
    /// The operation's number, `None` while the collector was off at
    /// its start.
    pub fn id(&self) -> Option<OpId> {
        self.inner.as_ref().map(|state| state.id)
    }

    /// The operation's end record is also in this thread.
    #[must_use]
    pub fn with_thread(mut self, key: ThreadKey) -> Self {
        self.log = self.log.with_thread(key);
        self
    }

    /// The operation's end record is also in this thread, for a thread
    /// that is known only while the operation runs. Added through a shared
    /// reference, like [`field`](Self::field), so a call that borrows the
    /// operation can still name what it started. A repeat counts once.
    pub fn add_thread(&self, key: ThreadKey) {
        let mut later = self.later_threads();
        if !later.contains(&key) {
            later.push(key);
        }
    }

    fn later_threads(&self) -> std::sync::MutexGuard<'_, Vec<ThreadKey>> {
        self.later_threads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
            cold.fields.push((key.to_owned(), cold_value(key, &value)));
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
    /// chain>`, the step only when a `try_time` step failed. The chain is
    /// also the field `reason`.
    pub fn fail(mut self, message: impl Display, error: &dyn Display) {
        if self.inner.is_none() && !self.log.wants(Level::Error) {
            self.ended = true;
            return;
        }
        let step = match self.progress() {
            Some(progress) => progress.failed_step.clone(),
            None => self.cold().failed_step.clone(),
        };
        let reason = format!("{error:#}");
        let text = match step {
            Some(step) => format!("{message} ({step}): {reason}"),
            None => format!("{message}: {reason}"),
        };
        self.field("reason", reason);
        self.write_end(Level::Error, text);
    }

    /// Writes the end record. A live operation writes the whole record
    /// through the handle, which feeds the console if it still collects
    /// and the file. An inert one writes to the file only.
    fn write_end(&mut self, level: Level, message: String) {
        self.ended = true;
        let later = std::mem::take(&mut *self.later_threads());
        for key in later {
            self.log = self.log.with_thread(key);
        }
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
/// kept for the log file only if the operation fails, so a long text is cut
/// now rather than when it is written.
fn cold_value(key: &str, value: &impl ToValue) -> Value {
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
#[path = "log_tests.rs"]
mod tests;
