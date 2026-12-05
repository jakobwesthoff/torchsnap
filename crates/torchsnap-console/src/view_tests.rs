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
