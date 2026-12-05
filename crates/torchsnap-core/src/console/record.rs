// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The record the console shows: one thing that happened, readable
//! without any other record (ADR 0084).

use std::fmt;
use std::time::{Duration, SystemTime};

use super::detail::{Detail, MAX_DETAILS};

/// A per-process operation number, never reused and never reset.
pub type OpId = u64;

/// Longest message a record keeps.
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024;
/// Most fields a record keeps. Later ones are dropped.
pub const MAX_FIELDS: usize = 16;
/// Longest field key a record keeps.
pub const MAX_KEY_BYTES: usize = 64;
/// Longest text value a record keeps.
pub const MAX_TEXT_VALUE_BYTES: usize = 512;

/// The fields of a host record that the log file takes, each with the
/// byte cap of its text. Every other field stays with the console: the
/// fields of an operation hold what a person typed (a search query, a
/// command), and a file users attach to bug reports must not.
pub const LOGGED_FIELDS: [(&str, usize); 1] = [("trap", 4 * 1024)];

/// The byte cap of the field `key` in the log file, or `None` when the
/// file does not take it.
pub fn logged_field_cap(key: &str) -> Option<usize> {
    LOGGED_FIELDS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, cap)| *cap)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub const ALL: [Level; 5] = [
        Level::Trace,
        Level::Debug,
        Level::Info,
        Level::Warn,
        Level::Error,
    ];

    /// Position in [`Level::ALL`], for per-level counters.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Warn and Error live in their own ring so that a stream of
    /// Debug records cannot push the errors out.
    pub(super) fn is_important(self) -> bool {
        self >= Level::Warn
    }

    pub fn label(self) -> &'static str {
        match self {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

/// Who wrote a record. The gadget a record is about is a separate
/// field: a host record about a gadget is `Host` with a gadget id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    Host,
    Guest,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Int(i64),
    Float(f64),
    Flag(bool),
    Duration(Duration),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Text(text) if text.chars().any(char::is_whitespace) => write!(f, "{text:?}"),
            Value::Text(text) => f.write_str(text),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Flag(b) => write!(f, "{b}"),
            Value::Duration(d) => f.write_str(&format_duration(*d)),
        }
    }
}

/// `850 us`, `12.4 ms`, `3.21 s`: three significant figures at most.
pub fn format_duration(duration: Duration) -> String {
    let micros = duration.as_micros();
    if micros < 1_000 {
        format!("{micros} us")
    } else if micros < 1_000_000 {
        format!("{:.1} ms", micros as f64 / 1_000.0)
    } else {
        format!("{:.2} s", micros as f64 / 1_000_000.0)
    }
}

/// What a field value can be made from. Unsigned integers above
/// `i64::MAX` become text, since a record has no unsigned variant.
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
        Value::Duration(*self)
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

impl ToValue for std::path::Path {
    fn to_value(&self) -> Value {
        Value::Text(self.display().to_string())
    }
}

impl ToValue for std::path::PathBuf {
    fn to_value(&self) -> Value {
        Value::Text(self.display().to_string())
    }
}

impl<T: ToValue + ?Sized> ToValue for &T {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// Gapless over everything the collector took, assigned when the
    /// record enters the buffer. Zero before that.
    pub seq: u64,
    /// The moment the record was written. For an operation that is
    /// its end, and the start is `time - duration`.
    pub time: SystemTime,
    pub level: Level,
    pub origin: Origin,
    /// The gadget the record is about.
    pub gadget: Option<String>,
    /// A dotted name such as `gadget.enable` for records written
    /// through a [`Log`](super::Log), a module path for records that
    /// came in through the `log` crate.
    pub target: String,
    pub message: String,
    pub fields: Vec<(String, Value)>,
    /// The time of the whole thing the record reports. Parts of it
    /// are `Value::Duration` fields.
    pub duration: Option<Duration>,
    /// The operation the record was written under.
    pub op: Option<OpId>,
    /// Named text the row does not show and a copy includes, such as the
    /// stack of an error.
    pub details: Vec<Detail>,
}

impl Record {
    /// A record with the time of now and nothing else set but the
    /// four things every record has.
    pub fn new(
        level: Level,
        origin: Origin,
        target: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            seq: 0,
            time: SystemTime::now(),
            level,
            origin,
            gadget: None,
            target: target.into(),
            message: message.into(),
            fields: Vec::new(),
            duration: None,
            op: None,
            details: Vec::new(),
        }
    }

    /// Apply the caps every record gets on its way in.
    pub(super) fn capped(mut self) -> Self {
        self.message = cut_middle(self.message, MAX_MESSAGE_BYTES);
        self.details.truncate(MAX_DETAILS);
        self.details = std::mem::take(&mut self.details)
            .into_iter()
            .map(Detail::capped)
            .collect();
        self.fields.truncate(MAX_FIELDS);
        for (key, value) in &mut self.fields {
            *key = cut_middle(std::mem::take(key), MAX_KEY_BYTES);
            let cap = match self.origin {
                Origin::Host => logged_field_cap(key).unwrap_or(MAX_TEXT_VALUE_BYTES),
                Origin::Guest => MAX_TEXT_VALUE_BYTES,
            };
            if let Value::Text(text) = value {
                *text = cut_middle(std::mem::take(text), cap);
            }
        }
        self
    }

    /// What the record counts against the buffer's byte bound: message,
    /// target, gadget, keys and text values. Struct and allocator
    /// overhead is not counted.
    pub(super) fn payload_bytes(&self) -> usize {
        let fields: usize = self
            .fields
            .iter()
            .map(|(key, value)| {
                key.len()
                    + match value {
                        Value::Text(text) => text.len(),
                        _ => 0,
                    }
            })
            .sum();
        let details: usize = self.details.iter().map(Detail::payload_bytes).sum();
        self.message.len()
            + self.target.len()
            + self.gadget.as_ref().map_or(0, String::len)
            + fields
            + details
    }

    /// The text a filter searches: message, target, gadget and the
    /// fields as `key=value`, lower-cased.
    pub fn haystack(&self) -> String {
        let mut text = String::with_capacity(self.payload_bytes() + 16 * self.fields.len());
        text.push_str(&self.message);
        text.push(' ');
        text.push_str(&self.target);
        if let Some(gadget) = &self.gadget {
            text.push(' ');
            text.push_str(gadget);
        }
        for (key, value) in &self.fields {
            text.push(' ');
            text.push_str(key);
            text.push('=');
            text.push_str(&value.to_string());
        }
        text.to_lowercase()
    }
}

/// Keep the head and the tail of `text` when it is longer than `max`
/// bytes and put a marker in between. The tail stays because
/// `{err:#}` puts the root cause last and a trap's backtrace ends
/// with the useful frames. Cuts fall on character boundaries.
pub fn cut_middle(text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    // The marker's digits are bounded by those of the full length, so
    // the result stays within `max` whatever the final count is.
    let reserved = marker(text.len()).len();
    let keep = max.saturating_sub(reserved);
    let mut head_end = keep - keep / 2;
    while !text.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = text.len() - keep / 2;
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    let left_out = tail_start - head_end;
    format!(
        "{}{}{}",
        &text[..head_end],
        marker(left_out),
        &text[tail_start..]
    )
}

fn marker(left_out: usize) -> String {
    format!("\u{2026} ({left_out} bytes left out) \u{2026}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_within_the_cap_is_kept_whole() {
        assert_eq!(cut_middle("short".into(), 64), "short");
    }

    #[test]
    fn a_long_message_keeps_its_first_and_last_characters() {
        let long = format!("first{}last", "x".repeat(1024 * 1024));
        let cut = cut_middle(long, MAX_MESSAGE_BYTES);
        assert!(cut.len() <= MAX_MESSAGE_BYTES, "len {}", cut.len());
        assert!(cut.starts_with("first"));
        assert!(cut.ends_with("last"));
        assert!(cut.contains("bytes left out"));
    }

    #[test]
    fn the_cut_counts_exactly_the_bytes_it_left_out() {
        let long = "a".repeat(1000);
        let cut = cut_middle(long, 100);
        let kept: usize = cut.chars().filter(|c| *c == 'a').count();
        let left: usize = cut
            .split("(")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|n| n.parse().ok())
            .expect("marker names a count");
        assert_eq!(kept + left, 1000);
    }

    #[test]
    fn cuts_fall_on_character_boundaries() {
        let long = "\u{00e4}".repeat(4000);
        let cut = cut_middle(long, 101);
        assert!(cut.len() <= 101);
        assert!(cut.starts_with('\u{00e4}') && cut.ends_with('\u{00e4}'));
    }

    #[test]
    fn a_record_gets_every_cap_on_its_way_in() {
        let mut record = Record::new(Level::Info, Origin::Host, "t", "m".repeat(10_000));
        record.fields = (0..40)
            .map(|i| {
                (
                    format!("key{}", "k".repeat(100)) + &i.to_string(),
                    Value::Text("v".repeat(2000)),
                )
            })
            .collect();
        let record = record.capped();
        assert_eq!(record.fields.len(), MAX_FIELDS);
        assert!(record.message.len() <= MAX_MESSAGE_BYTES);
        for (key, value) in &record.fields {
            assert!(key.len() <= MAX_KEY_BYTES);
            let Value::Text(text) = value else {
                panic!("text")
            };
            assert!(text.len() <= MAX_TEXT_VALUE_BYTES);
        }
    }

    #[test]
    fn a_record_keeps_four_details_and_counts_their_text_against_the_buffer() {
        let mut record = Record::new(Level::Error, Origin::Host, "t", "m");
        record.details = (0..6)
            .map(|n| Detail::text_named(format!("d{n}"), "x".repeat(100)))
            .collect();
        let before = record.payload_bytes();
        let record = record.capped();
        assert_eq!(record.details.len(), MAX_DETAILS);
        assert!(record.payload_bytes() < before);
        assert_eq!(
            record.payload_bytes(),
            1 + 1 + 4 * (2 + 100),
            "message, target and four details"
        );
    }

    #[test]
    fn details_are_not_searched() {
        let mut record = Record::new(Level::Error, Origin::Host, "t", "m");
        record.details = vec![Detail::text_named("note", "needle")];
        assert!(!record.haystack().contains("needle"));
    }

    #[test]
    fn unsigned_values_above_i64_max_become_text() {
        assert_eq!(5u64.to_value(), Value::Int(5));
        assert_eq!(u64::MAX.to_value(), Value::Text(u64::MAX.to_string()));
    }

    #[test]
    fn durations_print_in_the_unit_that_fits() {
        assert_eq!(format_duration(Duration::from_micros(850)), "850 us");
        assert_eq!(format_duration(Duration::from_micros(12_400)), "12.4 ms");
        assert_eq!(format_duration(Duration::from_millis(3210)), "3.21 s");
    }

    #[test]
    fn the_haystack_holds_message_target_gadget_and_fields_lowercase() {
        let mut record = Record::new(Level::Info, Origin::Host, "gadget.load", "Loaded Foo");
        record.gadget = Some("Hello-World".into());
        record
            .fields
            .push(("Cache".into(), Value::Text("miss".into())));
        let haystack = record.haystack();
        for needle in ["loaded foo", "gadget.load", "hello-world", "cache=miss"] {
            assert!(haystack.contains(needle), "{needle} in {haystack}");
        }
    }
}
