// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Logging for gadgets.
//!
//! The five macros [`trace!`](crate::trace), [`debug!`](crate::debug),
//! [`info!`](crate::info), [`warn!`](crate::warn) and
//! [`error!`](crate::error) take typed `key = value` pairs, a
//! semicolon and a format string:
//!
//! ```ignore
//! use torchsnap_gadget_sdk::prelude::*;
//!
//! info!("Enabled with {} petnames", names.len());
//! warn!(url = url, status = 503; "Fetch failed, keeping the cached list");
//! ```
//!
//! The macros ask the host whether it takes a record of their level
//! and format nothing when it does not. A release build of Torchsnap
//! takes warn and error records by default, and the user can choose a
//! more verbose level for the log file (error, warn, info, debug or
//! trace) in Settings, Developer. `trace!`, `debug!` and `info!` cost
//! one host call when the host takes no record of their level.
//!
//! Records, their pairs included, go into a log file that users attach to
//! bug reports, and the file writes a message as the gadget wrote it. The
//! value of the keys `query`, `command` and `argv` is written as
//! `<hidden>`, so a value the user typed belongs under one of those keys
//! or stays out of the record. Text inside a message or under another key
//! is not masked.
//!
//! Something that takes time is an [`Op`]. It writes one record when
//! it ends, with the time it took:
//!
//! ```ignore
//! let names = logging::op("Generated petnames")
//!     .run(|| generate_petnames(50_000));
//! ```

use std::fmt::Display;
use std::time::{Duration, Instant};

use crate::torchsnap::host::logging as wit;

/// How serious a record is.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// The value of a field. There is no unsigned variant: an unsigned integer
/// above the largest `i64` is written as text.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Int(i64),
    Float(f64),
    Flag(bool),
    /// A duration in microseconds.
    DurationUs(u64),
}

/// One typed key-value pair of a record.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub key: String,
    pub value: Value,
}

impl From<Level> for wit::Level {
    fn from(level: Level) -> Self {
        match level {
            Level::Trace => Self::Trace,
            Level::Debug => Self::Debug,
            Level::Info => Self::Info,
            Level::Warn => Self::Warn,
            Level::Error => Self::Error,
        }
    }
}

impl From<wit::Level> for Level {
    fn from(level: wit::Level) -> Self {
        match level {
            wit::Level::Trace => Self::Trace,
            wit::Level::Debug => Self::Debug,
            wit::Level::Info => Self::Info,
            wit::Level::Warn => Self::Warn,
            wit::Level::Error => Self::Error,
        }
    }
}

impl From<Value> for wit::Value {
    fn from(value: Value) -> Self {
        match value {
            Value::Text(text) => Self::Text(text),
            Value::Int(n) => Self::Int(n),
            Value::Float(x) => Self::Float(x),
            Value::Flag(b) => Self::Flag(b),
            Value::DurationUs(us) => Self::DurationUs(us),
        }
    }
}

impl From<wit::Value> for Value {
    fn from(value: wit::Value) -> Self {
        match value {
            wit::Value::Text(text) => Self::Text(text),
            wit::Value::Int(n) => Self::Int(n),
            wit::Value::Float(x) => Self::Float(x),
            wit::Value::Flag(b) => Self::Flag(b),
            wit::Value::DurationUs(us) => Self::DurationUs(us),
        }
    }
}

impl From<Field> for wit::Field {
    fn from(field: Field) -> Self {
        Self {
            key: field.key,
            value: field.value.into(),
        }
    }
}

impl From<wit::Field> for Field {
    fn from(field: wit::Field) -> Self {
        Self {
            key: field.key,
            value: field.value.into(),
        }
    }
}

// =========================================================
// The host boundary
//
// With the `testing` feature on, the logging import is the fake of
// `testing`, which keeps the records of the thread for the test.
// =========================================================

/// True while the host takes a record of `level`. What it takes
/// depends on how Torchsnap runs, so ask for every record and do not
/// keep the answer.
pub fn enabled(level: Level) -> bool {
    crate::imports::logging::enabled(level.into())
}

/// Write one record. `duration` is in microseconds and is the time
/// of the whole thing the record reports.
pub fn log(level: Level, message: &str, fields: &[Field], duration: Option<u64>) {
    let fields: Vec<wit::Field> = fields.iter().cloned().map(Into::into).collect();
    crate::imports::logging::log(level.into(), message, &fields, duration);
}

// =========================================================
// Values
// =========================================================

/// What a field value can be made from. An unsigned integer above
/// `i64::MAX` becomes text, since a record has no unsigned variant.
pub trait ToValue {
    fn to_value(&self) -> Value;
}

macro_rules! to_value_int {
    ($($ty:ty),*) => {$(
        impl ToValue for $ty {
            fn to_value(&self) -> Value {
                Value::Int(i64::from(*self))
            }
        }
    )*};
}
to_value_int!(i8, i16, i32, i64, u8, u16, u32);

impl ToValue for u64 {
    fn to_value(&self) -> Value {
        i64::try_from(*self).map_or_else(|_| Value::Text(self.to_string()), Value::Int)
    }
}

impl ToValue for usize {
    fn to_value(&self) -> Value {
        (*self as u64).to_value()
    }
}

impl ToValue for f64 {
    fn to_value(&self) -> Value {
        Value::Float(*self)
    }
}

impl ToValue for f32 {
    fn to_value(&self) -> Value {
        Value::Float(f64::from(*self))
    }
}

impl ToValue for bool {
    fn to_value(&self) -> Value {
        Value::Flag(*self)
    }
}

impl ToValue for Duration {
    fn to_value(&self) -> Value {
        Value::DurationUs(micros(*self))
    }
}

impl ToValue for str {
    fn to_value(&self) -> Value {
        Value::Text(self.to_owned())
    }
}

impl ToValue for String {
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
}

impl<T: ToValue + ?Sized> ToValue for &T {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
}

/// A value shown through `Display`, for anything that has no
/// `ToValue` of its own: `info!(error = logging::display(&e); "failed")`.
pub struct Shown<T>(T);

pub fn display<T: Display>(value: T) -> Shown<T> {
    Shown(value)
}

impl<T: Display> ToValue for Shown<T> {
    fn to_value(&self) -> Value {
        Value::Text(self.0.to_string())
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

/// Build one field. The macros call this.
#[doc(hidden)]
pub fn field(key: &str, value: &dyn ToValue) -> Field {
    Field {
        key: key.to_owned(),
        value: value.to_value(),
    }
}

// =========================================================
// Macros
// =========================================================

/// Write a record at the level of the macro that calls this.
#[macro_export]
#[doc(hidden)]
macro_rules! __log {
    ($level:ident ; $($key:ident = $value:expr),* ; $($format:tt)+) => {{
        if $crate::logging::enabled($crate::logging::Level::$level) {
            let fields = [$($crate::logging::field(::std::stringify!($key), &$value)),*];
            $crate::logging::log(
                $crate::logging::Level::$level,
                &::std::format!($($format)+),
                &fields,
                ::std::option::Option::None,
            );
        }
    }};
}

/// Log at `trace` level. See the module documentation for the syntax.
#[macro_export]
macro_rules! trace {
    ($($key:ident = $value:expr),+ ; $($format:tt)+) => {
        $crate::__log!(Trace ; $($key = $value),+ ; $($format)+)
    };
    ($($format:tt)+) => { $crate::__log!(Trace ; ; $($format)+) };
}

/// Log at `debug` level. See the module documentation for the syntax.
#[macro_export]
macro_rules! debug {
    ($($key:ident = $value:expr),+ ; $($format:tt)+) => {
        $crate::__log!(Debug ; $($key = $value),+ ; $($format)+)
    };
    ($($format:tt)+) => { $crate::__log!(Debug ; ; $($format)+) };
}

/// Log at `info` level. See the module documentation for the syntax.
#[macro_export]
macro_rules! info {
    ($($key:ident = $value:expr),+ ; $($format:tt)+) => {
        $crate::__log!(Info ; $($key = $value),+ ; $($format)+)
    };
    ($($format:tt)+) => { $crate::__log!(Info ; ; $($format)+) };
}

/// Log at `warn` level. See the module documentation for the syntax.
#[macro_export]
macro_rules! warn {
    ($($key:ident = $value:expr),+ ; $($format:tt)+) => {
        $crate::__log!(Warn ; $($key = $value),+ ; $($format)+)
    };
    ($($format:tt)+) => { $crate::__log!(Warn ; ; $($format)+) };
}

/// Log at `error` level. See the module documentation for the syntax.
#[macro_export]
macro_rules! error {
    ($($key:ident = $value:expr),+ ; $($format:tt)+) => {
        $crate::__log!(Error ; $($key = $value),+ ; $($format)+)
    };
    ($($format:tt)+) => { $crate::__log!(Error ; ; $($format)+) };
}

// =========================================================
// Operations
// =========================================================

/// Something that takes time. It writes one record when it ends:
/// Info from [`finish`](Op::finish), Error from [`fail`](Op::fail),
/// Warn when it is dropped without either. A panic traps the whole
/// component and the host reports it, so the drop case covers an
/// early `return`.
///
/// While the host takes no record of the operation's levels it reads
/// no clock.
pub struct Op {
    message: String,
    started: Option<Instant>,
    fields: Vec<Field>,
    ended: bool,
}

/// Start an operation. `message` is what the record says when the
/// operation succeeds.
pub fn op(message: impl Into<String>) -> Op {
    Op {
        message: message.into(),
        // Error is the highest level an operation writes, so a host
        // that takes no Error record takes none of the others either.
        started: enabled(Level::Error).then(Instant::now),
        fields: Vec::new(),
        ended: false,
    }
}

impl Op {
    /// Add a field to the record the operation writes.
    pub fn field(mut self, key: &str, value: impl ToValue) -> Self {
        self.set_field(key, value);
        self
    }

    /// [`field`](Self::field) for an operation that is held in a
    /// variable.
    pub fn set_field(&mut self, key: &str, value: impl ToValue) {
        if self.started.is_some() {
            self.fields.push(field(key, &value));
        }
    }

    /// Write the Info record with the time since the operation began.
    pub fn finish(mut self) {
        self.write(Level::Info, None);
    }

    /// Write an Error record: the message, then the error.
    pub fn fail(mut self, error: &dyn Display) {
        let text = format!("{}: {error}", self.message);
        self.write(Level::Error, Some(text));
    }

    /// Run `work` and finish on `Ok`, fail on `Err`.
    pub fn run<T, E: Display>(self, work: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let result = work();
        match &result {
            Ok(_) => self.finish(),
            Err(error) => self.fail(error),
        }
        result
    }

    fn write(&mut self, level: Level, message: Option<String>) {
        self.ended = true;
        let Some(started) = self.started else { return };
        if !enabled(level) {
            return;
        }
        let message = message.as_deref().unwrap_or(&self.message);
        log(
            level,
            message,
            &self.fields,
            Some(micros(started.elapsed())),
        );
    }
}

impl Drop for Op {
    fn drop(&mut self) {
        if !self.ended {
            let text = format!("{} ended without a result", self.message);
            self.write(Level::Warn, Some(text));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::testing::Fakes;

    fn set_min_level(min: Option<Level>) {
        Fakes::current().set_log_level(min);
    }

    fn set_enabled(enabled: bool) {
        set_min_level(enabled.then_some(Level::Trace));
    }

    fn take() -> Vec<crate::testing::LogRecord> {
        Fakes::current().take_logs()
    }

    fn fresh() {
        set_enabled(true);
        take();
    }

    /// The generated types derive no `PartialEq`, so tests compare
    /// what they print.
    fn shown(value: impl std::fmt::Debug) -> String {
        format!("{value:?}")
    }

    #[test]
    fn unsigned_values_above_i64_max_become_text() {
        assert_eq!(shown(5u64.to_value()), shown(Value::Int(5)));
        assert_eq!(
            shown(u64::MAX.to_value()),
            shown(Value::Text(u64::MAX.to_string()))
        );
    }

    #[test]
    fn a_duration_is_written_in_microseconds() {
        assert_eq!(
            shown(Duration::from_millis(3).to_value()),
            shown(Value::DurationUs(3_000))
        );
    }

    #[test]
    fn display_wraps_anything_that_prints() {
        assert_eq!(
            shown(display(2.5f64).to_value()),
            shown(Value::Text("2.5".into()))
        );
    }

    #[test]
    fn a_macro_writes_typed_fields_in_order_with_the_formatted_message() {
        fresh();
        crate::warn!(url = "https://x", status = 503, cached = true; "Fetch of {} failed", "list");
        let written = take();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].level, Level::Warn);
        assert_eq!(written[0].message, "Fetch of list failed");
        assert_eq!(
            shown(&written[0].fields),
            shown(vec![
                field("url", &"https://x"),
                field("status", &503),
                field("cached", &true),
            ])
        );
        assert_eq!(written[0].duration, None);
    }

    #[test]
    fn a_macro_without_fields_takes_a_plain_format_string() {
        fresh();
        crate::info!("Enabled with {} petnames", 3);
        crate::trace!("t");
        crate::debug!("d");
        crate::error!("e");
        let levels: Vec<_> = take().into_iter().map(|w| w.level).collect();
        assert_eq!(
            levels,
            [Level::Info, Level::Trace, Level::Debug, Level::Error]
        );
    }

    #[test]
    fn a_macro_formats_nothing_while_the_host_does_not_collect() {
        struct Counts<'a>(&'a Cell<u32>);
        impl Display for Counts<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.set(self.0.get() + 1);
                f.write_str("x")
            }
        }
        fresh();
        let formatted = Cell::new(0);
        set_enabled(false);
        crate::info!(n = 1; "{}", Counts(&formatted));
        assert_eq!(formatted.get(), 0);
        assert!(take().is_empty());
        set_enabled(true);
    }

    #[test]
    fn finish_writes_one_info_record_with_the_duration_and_fields() {
        fresh();
        op("Generated petnames").field("count", 50_000).finish();
        let written = take();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].level, Level::Info);
        assert_eq!(written[0].message, "Generated petnames");
        assert_eq!(
            shown(&written[0].fields),
            shown(vec![field("count", &50_000)])
        );
        assert!(written[0].duration.is_some());
    }

    #[test]
    fn run_finishes_on_ok_and_fails_with_the_error_on_err() {
        fresh();
        let ok: Result<u32, String> = op("Loaded bookmarks").run(|| Ok(3));
        assert_eq!(ok, Ok(3));
        let err: Result<u32, String> = op("Loaded bookmarks").run(|| Err("no file".into()));
        assert!(err.is_err());
        let written = take();
        assert_eq!(written[0].level, Level::Info);
        assert_eq!(written[1].level, Level::Error);
        assert_eq!(written[1].message, "Loaded bookmarks: no file");
    }

    #[test]
    fn an_operation_dropped_by_an_early_return_writes_one_warn_record() {
        fn work() -> Result<(), &'static str> {
            let op = op("Synced");
            Err("early")?;
            op.finish();
            Ok(())
        }
        fresh();
        assert!(work().is_err());
        let written = take();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].level, Level::Warn);
        assert_eq!(written[0].message, "Synced ended without a result");
    }

    #[test]
    fn an_operation_while_the_host_does_not_collect_writes_nothing() {
        fresh();
        set_enabled(false);
        op("Quiet").field("n", 1).finish();
        let dropped = op("Dropped");
        drop(dropped);
        set_enabled(true);
        assert!(take().is_empty());
    }

    #[test]
    fn a_macro_formats_only_the_levels_the_host_takes() {
        struct Counts<'a>(&'a Cell<u32>);
        impl Display for Counts<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.set(self.0.get() + 1);
                f.write_str("x")
            }
        }
        fresh();
        let formatted = Cell::new(0);
        set_min_level(Some(Level::Warn));
        crate::trace!("{}", Counts(&formatted));
        crate::debug!("{}", Counts(&formatted));
        crate::info!("{}", Counts(&formatted));
        assert_eq!(formatted.get(), 0);
        assert!(take().is_empty());

        crate::warn!("{}", Counts(&formatted));
        crate::error!("{}", Counts(&formatted));
        assert_eq!(formatted.get(), 2);
        let levels: Vec<_> = take().into_iter().map(|w| w.level).collect();
        assert_eq!(levels, [Level::Warn, Level::Error]);
        set_enabled(true);
    }

    #[test]
    fn an_operation_that_only_warn_and_error_reach_skips_the_info_record_and_keeps_the_rest() {
        fresh();
        set_min_level(Some(Level::Warn));
        op("Quiet").field("n", 1).finish();
        let failed: Result<(), &str> = op("Loaded").run(|| Err("no file"));
        assert!(failed.is_err());
        drop(op("Dropped"));
        let written = take();
        let seen: Vec<_> = written
            .iter()
            .map(|w| (w.level, w.message.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (Level::Error, "Loaded: no file"),
                (Level::Warn, "Dropped ended without a result"),
            ]
        );
        assert!(written.iter().all(|w| w.duration.is_some()));
        set_enabled(true);
    }
}
