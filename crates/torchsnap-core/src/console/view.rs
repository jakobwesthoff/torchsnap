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

use super::collector::Batch;
use super::record::{Level, OpId, Origin, Record, format_duration};

/// Rows the view keeps. The oldest go first. This is the bound the
/// list was measured with (10,000 rows of up to eight lines).
pub const MAX_ROWS: usize = 10_000;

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
    /// Lower-cased.
    text: String,
    op: Option<OpId>,
    missed: u64,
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
            text: String::new(),
            op: None,
            missed: 0,
        }
    }

    // ---- feeding ------------------------------------------------

    /// Append what one read of the subscription returned. A batch that
    /// missed records puts one gap marker in front of its first record.
    /// The answer says what changed in [`visible_rows`](Self::visible_rows),
    /// so a list that mirrors it need not filter every row again.
    pub fn apply(&mut self, batch: Batch) -> Applied {
        let mut applied = Applied::default();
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
            if self.row_passes(&row) {
                applied.added.push(row.clone());
            }
            self.rows.push_back(row);
        }
        while self.rows.len() > MAX_ROWS {
            let Some(evicted) = self.rows.pop_front() else {
                break;
            };
            if self.row_passes(&evicted) {
                applied.removed_front += 1;
            }
            if let Row::Record(record) = &evicted {
                self.forget(record);
            }
        }
        applied
    }

    fn row_passes(&self, row: &Row) -> bool {
        match row {
            Row::Record(record) => self.passes(record),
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
    }

    /// "All sources".
    pub fn show_all_sources(&mut self) {
        self.hidden_sources.clear();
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
    }

    // ---- text and operation ---------------------------------------

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Case-insensitive substring over message, target, gadget id and
    /// the fields as `key=value`.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_lowercase();
    }

    pub fn operation(&self) -> Option<OpId> {
        self.op
    }

    /// Narrow the list to the records of one operation, also when the
    /// operation's own record is not held.
    pub fn set_operation(&mut self, op: Option<OpId>) {
        self.op = op;
    }

    /// Whether the operation or a source that has records narrows the
    /// list. A hidden source without a record left narrows nothing, so it
    /// does not count.
    pub fn narrowed(&self) -> bool {
        self.op.is_some()
            || self
                .source_counts
                .keys()
                .any(|source| self.hidden_sources.contains(source))
    }

    /// Drops the operation and shows every source again. The text and the
    /// levels stay.
    pub fn clear_narrowing(&mut self) {
        self.op = None;
        self.hidden_sources.clear();
    }

    // ---- reading ------------------------------------------------

    fn passes(&self, record: &Record) -> bool {
        self.levels_shown[record.level.index()]
            && !self.hidden_sources.contains(&Source::of(record))
            && self.op.is_none_or(|op| record.op == Some(op))
            && (self.text.is_empty() || record.haystack().contains(&self.text))
    }

    /// The rows to draw, in the order they were written. Gap markers
    /// always pass.
    pub fn visible_rows(&self) -> Vec<&Row> {
        self.rows
            .iter()
            .filter(|row| self.row_passes(row))
            .collect()
    }

    /// Records that pass the filters.
    pub fn shown_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| matches!(row, Row::Record(record) if self.passes(record)))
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
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::console::record::Value;

    fn record(level: Level, gadget: Option<&str>, message: &str) -> Arc<Record> {
        let mut record = Record::new(level, Origin::Host, "test", message);
        record.gadget = gadget.map(str::to_owned);
        Arc::new(record)
    }

    fn batch(records: Vec<Arc<Record>>, missed: u64) -> Batch {
        Batch { records, missed }
    }

    fn messages(view: &View) -> Vec<String> {
        view.visible_rows()
            .iter()
            .map(|row| match row {
                Row::Record(record) => record.message.clone(),
                Row::Gap { missed } => format!("gap {missed}"),
            })
            .collect()
    }

    // ---- sources -------------------------------------------------

    #[test]
    fn unchecking_one_source_from_all_hides_only_that_one() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Info, Some("a"), "from a"),
                record(Level::Info, Some("b"), "from b"),
                record(Level::Info, Some("c"), "from c"),
            ],
            0,
        ));
        view.set_source_shown(&Source::Gadget("b".into()), false);
        assert_eq!(messages(&view), ["from a", "from c"]);
        view.set_source_shown(&Source::Gadget("b".into()), true);
        assert_eq!(messages(&view), ["from a", "from b", "from c"]);
    }

    #[test]
    fn a_source_that_appears_later_is_shown() {
        let mut view = View::new();
        view.apply(batch(vec![record(Level::Info, Some("a"), "a")], 0));
        view.set_source_shown(&Source::Gadget("a".into()), false);
        view.apply(batch(vec![record(Level::Info, Some("d"), "from d")], 0));
        assert_eq!(messages(&view), ["from d"]);
    }

    #[test]
    fn records_without_a_gadget_are_the_torchsnap_source() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Info, None, "own"),
                record(Level::Info, Some("a"), "a"),
            ],
            0,
        ));
        assert_eq!(
            view.sources(),
            [Source::Torchsnap, Source::Gadget("a".into())]
        );
        view.set_source_shown(&Source::Torchsnap, false);
        assert_eq!(messages(&view), ["a"]);
    }

    #[test]
    fn only_source_hides_every_other_one_and_all_sources_undoes_it() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Info, Some("a"), "a"),
                record(Level::Info, Some("b"), "b"),
                record(Level::Info, None, "own"),
            ],
            0,
        ));
        view.only_source(&Source::Gadget("b".into()));
        assert_eq!(messages(&view), ["b"]);
        view.show_all_sources();
        assert_eq!(view.shown_count(), 3);
    }

    #[test]
    fn a_source_with_no_record_left_leaves_the_list() {
        let mut view = View::new();
        view.apply(batch(vec![record(Level::Info, Some("a"), "a")], 0));
        view.clear();
        assert!(view.sources().is_empty());
    }

    // ---- what a batch changed in the visible list ---------------

    fn shown(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Record(record) => record.message.clone(),
                Row::Gap { missed } => format!("gap {missed}"),
            })
            .collect()
    }

    #[test]
    fn a_batch_reports_the_visible_rows_it_added_and_none_that_a_filter_hides() {
        let mut view = View::new();
        view.set_level_shown(Level::Info, false);
        let applied = view.apply(batch(
            vec![
                record(Level::Info, None, "hidden"),
                record(Level::Error, None, "shown"),
            ],
            2,
        ));
        assert_eq!(shown(&applied.added), ["gap 2", "shown"]);
        assert_eq!(applied.removed_front, 0);
    }

    #[test]
    fn evicting_the_oldest_rows_reports_how_many_visible_rows_left_the_front() {
        let mut view = View::new();
        view.set_level_shown(Level::Info, false);
        view.apply(batch(vec![record(Level::Error, None, "old error")], 0));
        let records: Vec<_> = (0..MAX_ROWS)
            .map(|i| record(Level::Info, None, &format!("info {i}")))
            .collect();
        let applied = view.apply(batch(records, 0));
        assert!(applied.added.is_empty());
        assert_eq!(applied.removed_front, 1, "the error row was evicted");
        assert!(view.visible_rows().is_empty());
    }

    // ---- gaps ----------------------------------------------------

    #[test]
    fn a_batch_that_missed_records_puts_one_marker_in_front_and_hides_no_row() {
        let mut view = View::new();
        view.apply(batch(vec![record(Level::Info, None, "before")], 0));
        view.apply(batch(
            vec![
                record(Level::Info, None, "x"),
                record(Level::Error, None, "y"),
            ],
            5,
        ));
        assert_eq!(messages(&view), ["before", "gap 5", "x", "y"]);
        assert_eq!(view.missed(), 5);
    }

    #[test]
    fn a_marker_stays_when_filters_hide_the_records_around_it() {
        let mut view = View::new();
        view.apply(batch(vec![record(Level::Info, None, "x")], 3));
        view.set_text("nothing matches this");
        assert_eq!(messages(&view), ["gap 3"]);
    }

    // ---- levels --------------------------------------------------

    #[test]
    fn trace_starts_hidden_and_the_others_shown() {
        let view = View::new();
        assert!(!view.level_shown(Level::Trace));
        for level in [Level::Debug, Level::Info, Level::Warn, Level::Error] {
            assert!(view.level_shown(level), "{level:?}");
        }
    }

    #[test]
    fn level_counts_cover_hidden_records_too() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Trace, None, "t1"),
                record(Level::Trace, None, "t2"),
                record(Level::Error, None, "e"),
            ],
            0,
        ));
        assert_eq!(view.level_count(Level::Trace), 2);
        assert_eq!(view.level_count(Level::Error), 1);
        assert_eq!(messages(&view), ["e"]);
        assert_eq!((view.shown_count(), view.total_count()), (1, 3));
        view.set_level_shown(Level::Trace, true);
        assert_eq!(view.shown_count(), 3);
    }

    // ---- text and operation -------------------------------------

    #[test]
    fn the_text_filter_matches_message_target_gadget_and_fields_case_insensitively() {
        let mut view = View::new();
        let mut with_field = Record::new(Level::Info, Origin::Host, "gadget.load", "Loaded");
        with_field.gadget = Some("Hello-World".into());
        with_field
            .fields
            .push(("cache".into(), Value::Text("miss".into())));
        view.apply(batch(
            vec![Arc::new(with_field), record(Level::Info, None, "unrelated")],
            0,
        ));
        for needle in ["LOADED", "gadget.load", "hello-world", "cache=miss"] {
            view.set_text(needle);
            assert_eq!(messages(&view), ["Loaded"], "{needle}");
        }
    }

    #[test]
    fn the_operation_filter_shows_only_that_operations_records_even_without_its_own() {
        let mut view = View::new();
        let mut inside = Record::new(Level::Info, Origin::Guest, "gadget.log", "inside");
        inside.op = Some(17);
        let mut other = Record::new(Level::Info, Origin::Guest, "gadget.log", "other");
        other.op = Some(18);
        view.apply(batch(
            vec![
                Arc::new(inside),
                Arc::new(other),
                record(Level::Info, None, "none"),
            ],
            0,
        ));
        view.set_operation(Some(17));
        assert_eq!(messages(&view), ["inside"]);
        view.set_operation(None);
        assert_eq!(view.shown_count(), 3);
    }

    #[test]
    fn a_fresh_view_and_a_text_or_level_filter_do_not_narrow() {
        let mut view = View::new();
        view.apply(batch(vec![record(Level::Info, Some("a"), "a")], 0));
        assert!(!view.narrowed());
        view.set_text("a");
        view.set_level_shown(Level::Debug, false);
        assert!(!view.narrowed());
    }

    #[test]
    fn an_operation_narrows() {
        let mut view = View::new();
        view.set_operation(Some(3));
        assert!(view.narrowed());
        view.set_operation(None);
        assert!(!view.narrowed());
    }

    #[test]
    fn a_hidden_source_with_records_narrows() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Info, Some("a"), "a"),
                record(Level::Info, Some("b"), "b"),
            ],
            0,
        ));
        view.set_source_shown(&Source::Gadget("a".into()), false);
        assert!(view.narrowed());
        view.show_all_sources();
        assert!(!view.narrowed());
    }

    #[test]
    fn a_hidden_source_with_no_record_left_does_not_narrow() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Info, Some("a"), "a"),
                record(Level::Info, Some("b"), "b"),
            ],
            0,
        ));
        view.only_source(&Source::Gadget("a".into()));
        view.clear();
        assert!(!view.narrowed());
    }

    #[test]
    fn clearing_the_narrowing_restores_operation_and_sources_and_keeps_text_and_levels() {
        let mut view = View::new();
        let mut op_record = Record::new(Level::Info, Origin::Host, "test", "keep op");
        op_record.gadget = Some("a".into());
        op_record.op = Some(9);
        view.apply(batch(
            vec![
                Arc::new(op_record),
                record(Level::Info, Some("a"), "keep other"),
                record(Level::Info, Some("b"), "keep b"),
                record(Level::Info, Some("a"), "drop"),
            ],
            0,
        ));
        view.set_text("keep");
        view.set_level_shown(Level::Warn, false);
        view.only_source(&Source::Gadget("a".into()));
        view.set_operation(Some(9));
        assert_eq!(messages(&view), ["keep op"]);

        view.clear_narrowing();

        assert!(!view.narrowed());
        assert_eq!(view.operation(), None);
        assert_eq!(messages(&view), ["keep op", "keep other", "keep b"]);
        assert_eq!(view.text(), "keep");
        assert!(!view.level_shown(Level::Warn));
    }

    // ---- bound and clear -----------------------------------------

    #[test]
    fn the_view_keeps_the_newest_10000_rows_and_the_counts_follow() {
        let mut view = View::new();
        let records: Vec<_> = (0..MAX_ROWS + 50)
            .map(|i| record(Level::Info, Some("a"), &i.to_string()))
            .collect();
        view.apply(batch(records, 0));
        assert_eq!(view.total_count(), MAX_ROWS);
        assert_eq!(view.level_count(Level::Info), MAX_ROWS);
        assert_eq!(view.visible_rows().len(), MAX_ROWS);
        assert_eq!(messages(&view)[0], "50");
    }

    #[test]
    fn clear_drops_the_rows_and_the_miss_count_but_keeps_the_filters() {
        let mut view = View::new();
        view.set_level_shown(Level::Trace, true);
        view.apply(batch(vec![record(Level::Info, None, "x")], 4));
        view.clear();
        assert!(view.is_empty());
        assert_eq!(view.missed(), 0);
        assert!(view.visible_rows().is_empty());
        assert!(view.level_shown(Level::Trace));
    }

    // ---- copying -------------------------------------------------

    fn full_record() -> Record {
        let mut record = Record::new(
            Level::Info,
            Origin::Host,
            "gadget.enable",
            "Enabled hello-world",
        );
        record.gadget = Some("hello-world".into());
        record.duration = Some(Duration::from_micros(12_400));
        record.fields = vec![
            ("permissions".into(), Value::Text("clipboard".into())),
            ("tasks".into(), Value::Int(1)),
        ];
        record.op = Some(17);
        record.time = SystemTime::UNIX_EPOCH + Duration::from_millis(1_763_236_862_131);
        record
    }

    #[test]
    fn a_copy_line_has_time_level_source_host_target_message_duration_fields_and_op() {
        let line = View::copy_line_in(&full_record(), &chrono::Utc);
        assert_eq!(
            line,
            "2025-11-15 20:01:02.131 INFO hello-world host gadget.enable Enabled hello-world (12.4 ms) permissions=clipboard tasks=1 op=17"
        );
    }

    #[test]
    fn a_guest_record_has_no_host_tag_and_a_record_without_a_gadget_says_torchsnap() {
        let mut guest = full_record();
        guest.origin = Origin::Guest;
        assert!(!View::copy_line_in(&guest, &chrono::Utc).contains(" host "));
        let mut own = full_record();
        own.gadget = None;
        let line = View::copy_line_in(&own, &chrono::Utc);
        assert!(line.contains("INFO Torchsnap gadget.enable"), "{line}");
        assert!(!line.contains(" host "));
    }

    #[test]
    fn copy_all_returns_one_line_per_passing_row_with_the_gap_markers() {
        let mut view = View::new();
        view.apply(batch(
            vec![
                record(Level::Info, Some("a"), "one"),
                record(Level::Trace, Some("a"), "hidden trace"),
                record(Level::Info, Some("b"), "hidden source"),
            ],
            2,
        ));
        view.set_source_shown(&Source::Gadget("b".into()), false);
        let text = view.copy_all();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert_eq!(lines[0], "... 2 records were dropped before this point ...");
        assert!(lines[1].ends_with("test one"), "{}", lines[1]);
    }

    #[test]
    fn a_record_with_details_copies_as_its_line_and_each_detail_indented() {
        let mut with = (*record(Level::Error, None, "failed")).clone();
        with.details = vec![
            crate::console::Detail::text_named("stack", "frame 0\nframe 1"),
            crate::console::Detail::text_named("request", "GET /"),
        ];
        let line = View::copy_line(&with);

        assert_eq!(
            View::copy_record(&with),
            format!("{line}\n  stack:\n    frame 0\n    frame 1\n  request:\n    GET /")
        );
    }

    #[test]
    fn a_record_without_details_copies_as_its_line() {
        let plain = record(Level::Info, None, "fine");
        assert_eq!(View::copy_record(&plain), View::copy_line(&plain));
    }

    #[test]
    fn copy_all_stays_one_line_per_record_whatever_the_details() {
        let mut view = View::new();
        let mut with = (*record(Level::Error, None, "failed")).clone();
        with.details = vec![crate::console::Detail::text_named("stack", "a\nb")];
        view.apply(batch(vec![Arc::new(with)], 0));

        assert_eq!(view.copy_all().lines().count(), 1);
    }
}
