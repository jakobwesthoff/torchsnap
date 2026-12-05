// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the console window shows, without any UI toolkit: the rows, the
//! filters, the counts and the copy texts (ADR 0084). The window's
//! model feeds it batches and mirrors what it answers.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::sync::Arc;

use chrono::TimeZone;

use super::collector::{Batch, MAX_RECORDS};
use super::needle::Needle;
use super::record::{Level, OpId, Origin, Record, format_duration};
use super::thread::ThreadKey;

/// Rows the view keeps. The oldest go first. It is the number of records
/// the collector's ring holds, so the window shows all of them.
pub const MAX_ROWS: usize = MAX_RECORDS;

/// Whose records a row is about: a gadget, or Torchsnap itself for a
/// record without one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Torchsnap,
    Gadget(String),
}

impl Source {
    pub fn of(record: &Record) -> Self {
        record
            .gadget
            .as_ref()
            .map_or(Source::Torchsnap, |id| Source::Gadget(id.clone()))
    }

    pub fn label(&self) -> &str {
        match self {
            Source::Torchsnap => "Torchsnap",
            Source::Gadget(id) => id,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Row {
    Record(Arc<Record>),
    /// Records were evicted before the view read them. Shown in front
    /// of the batch that reported the loss, whatever the filters say.
    Gap {
        missed: u64,
    },
}

/// What [`View::apply`] changed in the visible rows.
#[derive(Debug, Clone, Default)]
pub struct Applied {
    /// Visible rows that joined the back, in order.
    pub added: Vec<Row>,
    /// Visible rows that left the front because the view is full.
    pub removed_front: usize,
}

pub struct View {
    rows: VecDeque<Row>,
    /// Over every held record, whatever the other filters say.
    level_counts: [usize; 5],
    levels_shown: [bool; 5],
    /// The set of hidden sources, so that a source that appears later
    /// is shown.
    hidden_sources: BTreeSet<Source>,
    source_counts: BTreeMap<Source, usize>,
    needle: Option<Needle>,
    op: Option<OpId>,
    thread: Option<ThreadKey>,
    missed: u64,
    /// How the list a window keeps relates to the filters, see
    /// [`refilter`](View::refilter).
    list: List,
}

/// What a window's list of passing rows holds, compared with the filters
/// as they are now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    /// The rows that pass the filters.
    Exact,
    /// The rows that passed before the text was extended: a superset of
    /// what passes now, in which every row that passes now is held.
    Wider,
    /// Anything else, or not known.
    Unknown,
}

impl Default for View {
    fn default() -> Self {
        Self::new()
    }
}

impl View {
    /// Error, Warn, Info and Debug start shown, Trace does not.
    pub fn new() -> Self {
        let mut levels_shown = [true; 5];
        levels_shown[Level::Trace.index()] = false;
        Self {
            rows: VecDeque::new(),
            level_counts: [0; 5],
            levels_shown,
            hidden_sources: BTreeSet::new(),
            source_counts: BTreeMap::new(),
            needle: None,
            op: None,
            thread: None,
            missed: 0,
            list: List::Exact,
        }
    }

    // ---- feeding ------------------------------------------------

    /// Append what one read of the subscription returned. A batch that
    /// missed records puts one gap marker in front of its first record.
    /// The answer says what changed in [`visible_rows`](Self::visible_rows),
    /// so a list that mirrors it need not filter every row again.
    pub fn apply(&mut self, batch: Batch) -> Applied {
        // What the batch adds and evicts is judged by the filters as they
        // are, which a list that has not caught up with them cannot take.
        if self.list != List::Exact {
            self.list = List::Unknown;
        }
        let mut applied = Applied::default();
        let mut scratch = String::new();
        if batch.missed > 0 {
            self.missed += batch.missed;
            let gap = Row::Gap {
                missed: batch.missed,
            };
            applied.added.push(gap.clone());
            self.rows.push_back(gap);
        }
        for record in batch.records {
            self.level_counts[record.level.index()] += 1;
            *self.source_counts.entry(Source::of(&record)).or_default() += 1;
            let row = Row::Record(record);
            if self.row_passes(&row, &mut scratch) {
                applied.added.push(row.clone());
            }
            self.rows.push_back(row);
        }
        while self.rows.len() > MAX_ROWS {
            let Some(evicted) = self.rows.pop_front() else {
                break;
            };
            if self.row_passes(&evicted, &mut scratch) {
                applied.removed_front += 1;
            }
            if let Row::Record(record) = &evicted {
                self.forget(record);
            }
        }
        applied
    }

    /// Brings `shown`, the list a window keeps of the rows that pass, up
    /// to the filters after they changed.
    ///
    /// `shown` has to be what [`apply`](Self::apply) and the last call of
    /// this method left it as, with what `apply` reported added and
    /// removed. When the only change since is a text that extends the one
    /// before, every row that passes now is in the list already, so the
    /// list is checked against the new text and nothing else is read. Any
    /// other change, or two changes before this call, takes every row.
    pub fn refilter(&mut self, shown: &mut VecDeque<Row>) {
        if self.list == List::Wider {
            let mut scratch = String::new();
            shown.retain(|row| self.row_passes(row, &mut scratch));
        } else {
            *shown = self.visible_rows().into_iter().cloned().collect();
        }
        self.list = List::Exact;
    }

    fn row_passes(&self, row: &Row, scratch: &mut String) -> bool {
        match row {
            Row::Record(record) => self.passes(record, scratch),
            Row::Gap { .. } => true,
        }
    }

    fn forget(&mut self, record: &Record) {
        self.level_counts[record.level.index()] -= 1;
        let source = Source::of(record);
        if let Some(count) = self.source_counts.get_mut(&source) {
            *count -= 1;
            if *count == 0 {
                self.source_counts.remove(&source);
            }
        }
    }

    /// Drop every row. The filters stay.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.level_counts = [0; 5];
        self.source_counts.clear();
        self.missed = 0;
        self.list = List::Unknown;
    }

    // ---- levels -------------------------------------------------

    pub fn level_count(&self, level: Level) -> usize {
        self.level_counts[level.index()]
    }

    pub fn level_shown(&self, level: Level) -> bool {
        self.levels_shown[level.index()]
    }

    pub fn set_level_shown(&mut self, level: Level, shown: bool) {
        self.levels_shown[level.index()] = shown;
        self.list = List::Unknown;
    }

    // ---- sources ------------------------------------------------

    /// Every source that has a record, Torchsnap first.
    pub fn sources(&self) -> Vec<Source> {
        self.source_counts.keys().cloned().collect()
    }

    pub fn source_shown(&self, source: &Source) -> bool {
        !self.hidden_sources.contains(source)
    }

    pub fn set_source_shown(&mut self, source: &Source, shown: bool) {
        if shown {
            self.hidden_sources.remove(source);
        } else {
            self.hidden_sources.insert(source.clone());
        }
        self.list = List::Unknown;
    }

    /// "All sources".
    pub fn show_all_sources(&mut self) {
        self.hidden_sources.clear();
        self.list = List::Unknown;
    }

    /// The quick way to one gadget: hide every other source that has a
    /// record. A source that appears later is shown.
    pub fn only_source(&mut self, source: &Source) {
        self.hidden_sources = self
            .source_counts
            .keys()
            .filter(|known| *known != source)
            .cloned()
            .collect();
        self.list = List::Unknown;
    }

    // ---- text and operation ---------------------------------------

    /// The filter text in lower case, empty when there is none.
    pub fn text(&self) -> &str {
        self.needle.as_ref().map_or("", Needle::as_str)
    }

    /// Case-insensitive substring over message, target, gadget id and
    /// the fields as `key=value` and the threads as `kind:id`, as
    /// [`Record::matches`] defines it.
    pub fn set_text(&mut self, text: &str) {
        let needle = Needle::new(text);
        if needle == self.needle {
            return;
        }
        // From a list that is exact or already wider than the filters, a
        // text that holds the old one (or the first text) only removes rows.
        let extends = match (&needle, &self.needle) {
            (Some(new), Some(old)) => new.narrows(old),
            (Some(_), None) => true,
            (None, _) => false,
        };
        self.list = if extends && self.list != List::Unknown {
            List::Wider
        } else {
            List::Unknown
        };
        self.needle = needle;
    }

    pub fn operation(&self) -> Option<OpId> {
        self.op
    }

    /// Narrow the list to the records of one operation, also when the
    /// operation's own record is not held.
    pub fn set_operation(&mut self, op: Option<OpId>) {
        self.op = op;
        self.list = List::Unknown;
    }

    pub fn thread(&self) -> Option<&ThreadKey> {
        self.thread.as_ref()
    }

    /// Narrow the list to the records in one thread.
    pub fn set_thread(&mut self, thread: Option<ThreadKey>) {
        self.thread = thread;
        self.list = List::Unknown;
    }

    /// The thread the keyboard filters by next for `record`. With no thread
    /// filter, or one the record is not in, that is its first thread. With
    /// one the record is in, it is the thread after it, and after the last
    /// the first again, so repeated presses go round. `None` for a record
    /// in no thread.
    pub fn next_thread_of(&self, record: &Record) -> Option<ThreadKey> {
        let current = self
            .thread
            .as_ref()
            .and_then(|active| record.threads.iter().position(|thread| thread == active));
        let next = current.map_or(0, |at| (at + 1) % record.threads.len());
        record.threads.get(next).cloned()
    }

    /// Whether the operation, the thread or a source that has records
    /// narrows the list. A hidden source without a record left narrows
    /// nothing, so it does not count.
    pub fn narrowed(&self) -> bool {
        self.op.is_some()
            || self.thread.is_some()
            || self
                .source_counts
                .keys()
                .any(|source| self.hidden_sources.contains(source))
    }

    /// Drops the operation and the thread and shows every source again. The
    /// text and the levels stay.
    pub fn clear_narrowing(&mut self) {
        self.op = None;
        self.thread = None;
        self.hidden_sources.clear();
        self.list = List::Unknown;
    }

    // ---- reading ------------------------------------------------

    /// `scratch` is the buffer [`Record::matches`] takes, so that one
    /// pass over the rows formats its non-text values into one allocation.
    fn passes(&self, record: &Record, scratch: &mut String) -> bool {
        self.levels_shown[record.level.index()]
            && !self.hidden_sources.contains(&Source::of(record))
            && self.op.is_none_or(|op| record.op == Some(op))
            && self
                .thread
                .as_ref()
                .is_none_or(|thread| record.threads.contains(thread))
            && self
                .needle
                .as_ref()
                .is_none_or(|needle| record.matches(needle, scratch))
    }

    /// The rows to draw, in the order they were written. Gap markers
    /// always pass.
    pub fn visible_rows(&self) -> Vec<&Row> {
        let mut scratch = String::new();
        self.rows
            .iter()
            .filter(|row| self.row_passes(row, &mut scratch))
            .collect()
    }

    /// Records that pass the filters.
    pub fn shown_count(&self) -> usize {
        let mut scratch = String::new();
        self.rows
            .iter()
            .filter(|row| matches!(row, Row::Record(record) if self.passes(record, &mut scratch)))
            .count()
    }

    /// Records held.
    pub fn total_count(&self) -> usize {
        self.level_counts.iter().sum()
    }

    /// Records missed since the view was built or cleared.
    pub fn missed(&self) -> u64 {
        self.missed
    }

    pub fn is_empty(&self) -> bool {
        self.total_count() == 0
    }

    // ---- copying ------------------------------------------------

    /// One line for one record, in the local time zone.
    pub fn copy_line(record: &Record) -> String {
        Self::copy_line_in(record, &chrono::Local)
    }

    /// [`copy_line`](Self::copy_line) in a given time zone.
    pub fn copy_line_in<Tz>(record: &Record, zone: &Tz) -> String
    where
        Tz: TimeZone,
        Tz::Offset: std::fmt::Display,
    {
        let time =
            zone.from_utc_datetime(&chrono::DateTime::<chrono::Utc>::from(record.time).naive_utc());
        let mut line = format!(
            "{} {} {}",
            time.format("%Y-%m-%d %H:%M:%S%.3f"),
            record.level.label(),
            Source::of(record).label(),
        );
        if record.origin == Origin::Host && record.gadget.is_some() {
            line.push_str(" host");
        }
        write!(line, " {} {}", record.target, record.message)
            .expect("writing to a String cannot fail");
        if let Some(duration) = record.duration {
            write!(line, " ({})", format_duration(duration))
                .expect("writing to a String cannot fail");
        }
        for (key, value) in &record.fields {
            write!(line, " {key}={value}").expect("writing to a String cannot fail");
        }
        if let Some(op) = record.op {
            write!(line, " op={op}").expect("writing to a String cannot fail");
        }
        if !record.threads.is_empty() {
            let keys: Vec<String> = record.threads.iter().map(ToString::to_string).collect();
            write!(line, " thread={}", keys.join(",")).expect("writing to a String cannot fail");
        }
        line
    }

    /// What a copy of one record puts on the clipboard: the line of
    /// [`copy_line`](Self::copy_line), then each detail as its name and its
    /// text indented by four spaces. A record without details copies as its
    /// line alone.
    ///
    /// The text of a stack is resolved here, which is slow the first time:
    /// call this off the threads that draw (see
    /// [`Detail::is_lazy`](super::Detail::is_lazy)).
    pub fn copy_record(record: &Record) -> String {
        let mut text = Self::copy_line(record);
        for detail in &record.details {
            write!(text, "\n  {}:", detail.name()).expect("writing to a String cannot fail");
            for line in detail.text().lines() {
                write!(text, "\n    {line}").expect("writing to a String cannot fail");
            }
        }
        text
    }

    /// Every row that passes the filters, one line each, gap markers
    /// included, whether or not the rows are on screen.
    pub fn copy_all(&self) -> String {
        let mut text = String::new();
        for row in self.visible_rows() {
            match row {
                Row::Record(record) => text.push_str(&Self::copy_line(record)),
                Row::Gap { missed } => {
                    write!(
                        text,
                        "... {missed} records were dropped before this point ..."
                    )
                    .expect("writing to a String cannot fail");
                }
            }
            text.push('\n');
        }
        text
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
