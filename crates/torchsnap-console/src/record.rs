// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The record the console shows: one thing that happened, readable
//! without any other record (ADR 0037).

use std::fmt::{self, Write as _};
use std::time::{Duration, SystemTime};

use torchsnap_base::search::{CaselessNeedle, FieldValue, Haystack, LazyText, Searchable};

use super::detail::{Detail, MAX_DETAILS};
use super::file_fields::field_cap;
use super::thread::{MAX_THREAD_ID_BYTES, ThreadKey};

/// A per-process operation number, never reused and never reset.
pub type OpId = u64;

/// Longest message a record keeps.
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024;
/// The key of the field that [`Record::fit_to`] appends to a record it
/// cut, holding the number of fields it dropped.
pub const FIELDS_LEFT_OUT_KEY: &str = "fields_left_out";
/// Longest field key a record keeps.
pub const MAX_KEY_BYTES: usize = 64;
/// Longest text value a record keeps.
pub const MAX_TEXT_VALUE_BYTES: usize = 512;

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

    /// Warn and Error, which the log file limits of a gadget budget apart
    /// from the levels below (ADR 0040).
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
            Value::Duration(d) => write_duration(f, *d),
        }
    }
}

/// `850 us`, `12.4 ms`, `3.21 s`: three significant figures at most.
pub fn format_duration(duration: Duration) -> String {
    let mut text = String::new();
    write_duration(&mut text, duration).expect("writing to a String cannot fail");
    text
}

/// [`format_duration`] into a writer, for the filter, which formats one
/// value per field of every record.
fn write_duration(out: &mut impl fmt::Write, duration: Duration) -> fmt::Result {
    let micros = duration.as_micros();
    if micros < 1_000 {
        write!(out, "{micros} us")
    } else if micros < 1_000_000 {
        write!(out, "{:.1} ms", micros as f64 / 1_000.0)
    } else {
        write!(out, "{:.2} s", micros as f64 / 1_000_000.0)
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
    /// The threads the record belongs to, in the order they were given
    /// (ADR 0037). An operation is one call, a thread is the records of one
    /// thing across calls, so a record is in as many threads as there are
    /// things it belongs to. The count has no cap: only host code sets them.
    pub threads: Vec<ThreadKey>,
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
            threads: Vec::new(),
            details: Vec::new(),
        }
    }

    /// Apply the caps every record gets on its way in.
    pub(super) fn capped(mut self) -> Self {
        self.message = cut_middle(self.message, MAX_MESSAGE_BYTES);
        for thread in &mut self.threads {
            thread.id = cut_middle(std::mem::take(&mut thread.id), MAX_THREAD_ID_BYTES);
        }
        self.details.truncate(MAX_DETAILS);
        self.details = std::mem::take(&mut self.details)
            .into_iter()
            .map(Detail::capped)
            .collect();
        for (key, value) in &mut self.fields {
            *key = cut_middle(std::mem::take(key), MAX_KEY_BYTES);
            let cap = field_cap(self.origin, key);
            if let Value::Text(text) = value {
                *text = cut_middle(std::mem::take(text), cap);
            }
        }
        self
    }

    /// Cut the record to `max_bytes` of payload by dropping fields from
    /// the end, and say how many went in a last field
    /// [`FIELDS_LEFT_OUT_KEY`]. A record has no count cap, so the byte
    /// budget of the ring that holds it is what bounds it: without this a
    /// record larger than the whole ring would stay in it alone.
    ///
    /// Only fields are dropped. A record that is over the budget by its
    /// message or details alone loses its fields and nothing else, as those
    /// have caps of their own.
    pub(super) fn fit_to(mut self, max_bytes: usize) -> Self {
        let mut bytes = self.payload_bytes();
        if bytes <= max_bytes {
            return self;
        }
        let mut left_out = 0_i64;
        // The marker's own key has to fit as well.
        while bytes + FIELDS_LEFT_OUT_KEY.len() > max_bytes {
            let Some(field) = self.fields.pop() else {
                break;
            };
            bytes -= field_payload_bytes(&field);
            left_out += 1;
        }
        if left_out > 0 {
            self.fields
                .push((FIELDS_LEFT_OUT_KEY.to_owned(), Value::Int(left_out)));
        }
        self
    }

    /// What the record counts against the buffer's byte bound: message,
    /// target, gadget, keys and text values, and the text of its threads.
    /// Struct and allocator overhead is not counted.
    pub(super) fn payload_bytes(&self) -> usize {
        let fields: usize = self.fields.iter().map(field_payload_bytes).sum();
        let details: usize = self.details.iter().map(Detail::payload_bytes).sum();
        let threads: usize = self.threads.iter().map(ThreadKey::payload_bytes).sum();
        self.message.len()
            + self.target.len()
            + self.gadget.as_ref().map_or(0, String::len)
            + fields
            + details
            + threads
    }

    /// Whether the console's text filter shows this record: the needle
    /// occurs in the message, target, gadget id, a field key, a field
    /// value or a thread as its `kind:id` text, or runs across the `=`
    /// between a key and its value. A needle does not run across any other
    /// two parts.
    ///
    /// `scratch` is the buffer for the values that are not text and for the
    /// threads. The caller reuses one for every record of a pass.
    pub fn matches(&self, needle: &CaselessNeedle, scratch: &mut String) -> bool {
        needle.matches(self, scratch)
    }
}

impl Searchable for Record {
    fn haystacks(&self) -> impl Iterator<Item = Haystack<'_>> {
        [Haystack::Text(&self.message), Haystack::Text(&self.target)]
            .into_iter()
            .chain(self.gadget.as_deref().map(Haystack::Text))
            .chain(self.fields.iter().map(|(key, value)| Haystack::Field {
                key,
                value: match value {
                    // Searched as it is, not as the row quotes it.
                    Value::Text(text) => FieldValue::Text(text),
                    other => FieldValue::Lazy(other),
                },
            }))
            .chain(self.threads.iter().map(|thread| Haystack::Lazy(thread)))
    }
}

impl LazyText for Value {
    fn write(&self, out: &mut String) {
        write!(out, "{self}").expect("writing to a String cannot fail");
    }

    /// For the kinds that write digits the test is on the characters
    /// alone, so it is a superset of what can occur: it never skips a
    /// needle that occurs, and a needle such as `4-2` writes a value it
    /// does not occur in. A flag writes one of two words, so its test is
    /// exact.
    fn may_contain(&self, needle: &str) -> bool {
        // The characters `Display` writes: `i64`'s for `Int`, `f64`'s
        // (`inf`, `NaN`, never an exponent) for `Float` and
        // `write_duration`'s for `Duration`.
        let made_of = |allowed: fn(char) -> bool| needle.chars().all(allowed);
        match self {
            Value::Int(_) => made_of(|c| c.is_ascii_digit() || c == '-'),
            Value::Float(_) => {
                made_of(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | 'i' | 'n' | 'f' | 'a'))
            }
            Value::Flag(_) => "true".contains(needle) || "false".contains(needle),
            Value::Duration(_) => {
                made_of(|c| c.is_ascii_digit() || matches!(c, '.' | ' ' | 'u' | 'm' | 's'))
            }
            Value::Text(_) => true,
        }
    }
}

/// What one field counts against the buffer's byte bound: its key and,
/// for text, its length.
fn field_payload_bytes((key, value): &(String, Value)) -> usize {
    key.len()
        + match value {
            Value::Text(text) => text.len(),
            _ => 0,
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
#[path = "record_tests.rs"]
mod tests;
