// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::{Duration, SystemTime};

use super::*;
use crate::collector::Limits;
use crate::record::Value;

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
fn the_text_filter_counts_and_lists_the_same_rows_and_clears_with_empty_text() {
    let mut view = View::new();
    view.apply(batch(
        vec![
            record(Level::Info, None, "alpha"),
            record(Level::Info, None, "ALPHA beta"),
            record(Level::Info, None, "gamma"),
        ],
        0,
    ));
    view.set_text("Alpha");
    assert_eq!(view.text(), "alpha");
    assert_eq!(messages(&view), ["alpha", "ALPHA beta"]);
    assert_eq!(view.shown_count(), 2);
    view.set_text("");
    assert_eq!(view.text(), "");
    assert_eq!(view.shown_count(), 3);
}

#[test]
fn rows_that_arrive_while_a_text_is_set_are_filtered_by_it() {
    let mut view = View::new();
    view.set_text("keep");
    let applied = view.apply(batch(
        vec![
            record(Level::Info, None, "keep this"),
            record(Level::Info, None, "drop this"),
        ],
        0,
    ));
    assert_eq!(applied.added.len(), 1);
    assert_eq!(messages(&view), ["keep this"]);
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
fn the_view_keeps_the_newest_rows_the_ring_can_hold_and_the_counts_follow() {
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
fn the_view_shows_every_record_of_a_full_ring() {
    let mut view = View::new();
    let held = Limits::default().max_records;
    let records: Vec<_> = (0..held)
        .map(|i| record(Level::Info, Some("a"), &i.to_string()))
        .collect();
    view.apply(batch(records, 0));
    assert_eq!(view.total_count(), held);
    assert_eq!(view.visible_rows().len(), held);
    assert_eq!(messages(&view)[0], "0");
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

// ---- narrowing while typing ------------------------------------

/// What the console window's model does with a view: it keeps the rows
/// that pass in a list, appends and trims it by what `apply` reports and
/// asks the view to bring it up to date after a filter changed.
struct Mirror {
    view: View,
    shown: VecDeque<Row>,
}

impl Mirror {
    fn new() -> Self {
        Self {
            view: View::new(),
            shown: VecDeque::new(),
        }
    }

    fn apply(&mut self, records: Vec<Arc<Record>>) {
        let applied = self.view.apply(batch(records, 0));
        for _ in 0..applied.removed_front.min(self.shown.len()) {
            self.shown.pop_front();
        }
        self.shown.extend(applied.added);
    }

    fn type_text(&mut self, text: &str) {
        self.view.set_text(text);
        self.view.refilter(&mut self.shown);
    }

    fn shown_messages(&self) -> Vec<String> {
        self.shown
            .iter()
            .map(|row| match row {
                Row::Record(record) => record.message.clone(),
                Row::Gap { missed } => format!("gap {missed}"),
            })
            .collect()
    }

    /// The list holds what a pass over every row gives, and the count of
    /// records agrees with it.
    fn assert_exact(&self, context: &str) {
        assert_eq!(self.shown_messages(), messages(&self.view), "{context}");
        let records = self
            .shown
            .iter()
            .filter(|row| matches!(row, Row::Record(_)))
            .count();
        assert_eq!(self.view.shown_count(), records, "{context}");
    }
}

fn typing_records() -> Vec<Arc<Record>> {
    vec![
        record(Level::Error, Some("a"), "error one"),
        record(Level::Warn, Some("b"), "warning two"),
        record(Level::Info, None, "ERRATIC three"),
        record(Level::Trace, None, "trace error"),
        record(Level::Info, Some("a"), "other"),
        record(Level::Debug, Some("b"), "Ärger and error"),
        record(Level::Info, None, "errx"),
    ]
}

#[test]
fn typing_letter_by_letter_gives_the_rows_of_a_fresh_filter_each_time() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.view.set_level_shown(Level::Trace, true);
    mirror.view.refilter(&mut mirror.shown);
    for typed in ["e", "er", "err", "erro", "error", "errorx"] {
        mirror.type_text(typed);
        mirror.assert_exact(typed);
        let mut fresh = View::new();
        fresh.set_level_shown(Level::Trace, true);
        fresh.apply(batch(typing_records(), 0));
        fresh.set_text(typed);
        assert_eq!(mirror.shown_messages(), messages(&fresh), "{typed}");
    }
    assert!(mirror.shown.is_empty());
}

#[test]
fn a_longer_text_rechecks_only_the_rows_the_list_still_holds() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.type_text("err");
    assert_eq!(
        mirror.shown_messages(),
        ["error one", "ERRATIC three", "Ärger and error", "errx"]
    );
    // A row the list lost is not looked for again by a longer text.
    mirror.shown.remove(2);
    mirror.type_text("erro");
    assert_eq!(mirror.shown_messages(), ["error one"]);
}

#[test]
fn deleting_a_letter_widens_the_rows_again() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    for typed in ["err", "erro", "err", "er", "e", ""] {
        mirror.type_text(typed);
        mirror.assert_exact(typed);
    }
    assert_eq!(mirror.shown.len(), 6);
}

#[test]
fn a_text_that_is_edited_not_extended_gives_the_rows_of_a_fresh_filter() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    for typed in ["err", "erx", "x", "warn", "WARNING", "other", "rr"] {
        mirror.type_text(typed);
        mirror.assert_exact(typed);
    }
    assert_eq!(
        mirror.shown_messages(),
        ["error one", "ERRATIC three", "Ärger and error", "errx"]
    );
}

#[test]
fn a_record_that_arrives_while_the_rows_are_narrowed_shows_when_it_matches() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.type_text("e");
    mirror.type_text("er");
    mirror.apply(vec![
        record(Level::Info, None, "a late error"),
        record(Level::Info, None, "a late note"),
    ]);
    mirror.assert_exact("arrival");
    assert!(mirror.shown_messages().contains(&"a late error".to_owned()));
    assert!(!mirror.shown_messages().contains(&"a late note".to_owned()));
    mirror.type_text("err");
    mirror.assert_exact("after typing on");
    mirror.type_text("e");
    mirror.assert_exact("after deleting");
}

#[test]
fn a_filter_that_changes_after_narrowing_gives_exact_rows() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.type_text("e");
    mirror.type_text("er");
    mirror.view.set_level_shown(Level::Trace, true);
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("trace shown");
    assert!(mirror.shown_messages().contains(&"trace error".to_owned()));
    mirror.type_text("err");
    mirror.view.set_level_shown(Level::Error, false);
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("error hidden");
    mirror.type_text("erro");
    mirror.view.only_source(&Source::Gadget("a".into()));
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("one source");
    mirror.type_text("error");
    mirror.view.show_all_sources();
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("all sources");
}

#[test]
fn the_operation_filter_after_narrowing_gives_exact_rows() {
    let mut in_op = Record::new(Level::Info, Origin::Host, "test", "error in op");
    in_op.op = Some(7);
    let mut mirror = Mirror::new();
    mirror.apply(vec![Arc::new(in_op), record(Level::Info, None, "error")]);
    mirror.type_text("er");
    mirror.view.set_operation(Some(7));
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("operation set");
    assert_eq!(mirror.shown_messages(), ["error in op"]);
    mirror.type_text("err");
    mirror.view.clear_narrowing();
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("operation cleared");
    assert_eq!(mirror.shown.len(), 2);
}

#[test]
fn clearing_after_narrowing_leaves_no_rows_and_new_ones_are_filtered() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.type_text("e");
    mirror.type_text("er");
    mirror.view.clear();
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("cleared");
    assert!(mirror.shown.is_empty());
    mirror.type_text("err");
    mirror.apply(typing_records());
    mirror.assert_exact("after refill");
    assert_eq!(mirror.shown.len(), 4);
}

#[test]
fn evictions_after_narrowing_keep_the_rows_exact() {
    let mut mirror = Mirror::new();
    let records: Vec<_> = (0..MAX_ROWS)
        .map(|i| {
            record(
                Level::Info,
                None,
                &format!("row {i} {}", if i % 3 == 0 { "error" } else { "fine" }),
            )
        })
        .collect();
    mirror.apply(records);
    mirror.type_text("e");
    mirror.type_text("er");
    mirror.type_text("err");
    mirror.apply(
        (0..100)
            .map(|i| record(Level::Info, None, &format!("late {i} error")))
            .collect(),
    );
    mirror.assert_exact("evicted");
    assert_eq!(mirror.view.total_count(), MAX_ROWS);
    assert!(mirror.shown_messages()[0].starts_with("row "));
    assert!(!mirror.shown_messages().contains(&"row 0 error".to_owned()));
}

#[test]
fn a_gap_marker_stays_through_narrowing() {
    let mut mirror = Mirror::new();
    let applied = mirror
        .view
        .apply(batch(vec![record(Level::Info, None, "error")], 4));
    mirror.shown.extend(applied.added);
    mirror.type_text("e");
    mirror.type_text("er");
    mirror.assert_exact("gap");
    assert_eq!(mirror.shown_messages(), ["gap 4", "error"]);
}

#[test]
fn an_ascii_text_extended_by_a_non_ascii_one_is_not_narrowed() {
    // The Kelvin sign lower-cases to `k`. A non-ASCII text finds it that
    // way, an ASCII text does not, so `äk` matches a row that `k` misses.
    let mut mirror = Mirror::new();
    mirror.apply(vec![record(Level::Info, None, "ä\u{212A}")]);
    mirror.type_text("k");
    assert!(mirror.shown.is_empty());
    mirror.type_text("äk");
    mirror.assert_exact("non-ASCII extension");
    assert_eq!(mirror.shown.len(), 1);
}

#[test]
fn a_non_ascii_text_narrows_like_an_ascii_one() {
    let mut mirror = Mirror::new();
    mirror.apply(vec![
        record(Level::Info, None, "größe Änderung"),
        record(Level::Info, None, "größe"),
        record(Level::Info, None, "grosse"),
    ]);
    for typed in ["ö", "ößε", "ö", "öße", "Änd", "ä"] {
        mirror.type_text(typed);
        mirror.assert_exact(typed);
    }
}

#[test]
fn two_changes_before_the_list_is_updated_give_exact_rows() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.type_text("err");
    // Narrowed, then widened, then narrowed again without an update in
    // between: the list was built for `err`, so it must not be trusted
    // for `e` + `x`.
    mirror.view.set_text("er");
    mirror.view.set_text("errx");
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("two changes");
    mirror.view.set_text("e");
    mirror.view.set_text("ex");
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("widened in between");
}

#[test]
fn a_batch_between_a_change_and_the_update_gives_exact_rows() {
    let mut mirror = Mirror::new();
    mirror.apply(typing_records());
    mirror.type_text("e");
    mirror.view.set_text("er");
    mirror.apply(vec![record(Level::Info, None, "error late")]);
    mirror.view.refilter(&mut mirror.shown);
    mirror.assert_exact("batch before update");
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
        crate::Detail::text_named("stack", "frame 0\nframe 1"),
        crate::Detail::text_named("request", "GET /"),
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
    with.details = vec![crate::Detail::text_named("stack", "a\nb")];
    view.apply(batch(vec![Arc::new(with)], 0));

    assert_eq!(view.copy_all().lines().count(), 1);
}
