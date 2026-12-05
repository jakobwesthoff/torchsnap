// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use super::*;

/// The ranges a source was asked for, in order.
type Asked = Arc<Mutex<Vec<Range<usize>>>>;

/// A source of `total` numbered rows that records every range it is asked
/// for.
fn numbered(total: usize) -> (RowSource<usize>, Asked) {
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    let source = RowSource::new(total, move |range: Range<usize>| {
        log.lock()
            .expect("no test panics holding it")
            .push(range.clone());
        range.collect()
    });
    (source, asked)
}

fn asked(log: &Mutex<Vec<Range<usize>>>) -> Vec<Range<usize>> {
    log.lock().expect("no test panics holding it").clone()
}

#[test]
fn a_source_tells_its_length_without_building_a_row() {
    let (source, log) = numbered(100_000);
    assert_eq!(source.len(), 100_000);
    assert!(!source.is_empty());
    assert!(source.is_source());
    assert_eq!(asked(&log), Vec::<Range<usize>>::new());
}

#[test]
fn a_range_of_a_source_builds_only_that_range_in_one_call() {
    let (source, log) = numbered(100_000);
    assert_eq!(source.into_range(900..905), vec![900, 901, 902, 903, 904]);
    assert_eq!(asked(&log), vec![900..905]);
}

#[test]
fn a_range_past_the_end_is_clamped_and_an_empty_one_asks_nothing() {
    let (source, log) = numbered(10);
    assert_eq!(source.clone().into_range(8..20), vec![8, 9]);
    assert_eq!(source.into_range(12..20), Vec::<usize>::new());
    assert_eq!(asked(&log), vec![8..10]);
}

#[test]
fn a_source_that_answers_too_many_rows_is_cut_to_the_range() {
    let source = RowSource::new(10, |range: Range<usize>| {
        (0..range.end * 2).collect::<Vec<_>>()
    });
    assert_eq!(source.into_range(2..4), vec![0, 1]);
}

#[test]
fn built_rows_give_their_range_and_all_of_them() {
    let rows = RowSource::from(vec!['a', 'b', 'c', 'd']);
    assert!(!rows.is_source());
    assert_eq!(rows.clone().into_range(1..3), vec!['b', 'c']);
    assert_eq!(rows.clone().into_range(3..9), vec!['d']);
    assert_eq!(rows.into_rows(), vec!['a', 'b', 'c', 'd']);
}

#[test]
fn the_built_rows_of_a_source_are_none_and_build_nothing() {
    let (source, log) = numbered(5);
    assert!(source.built().is_empty());
    assert_eq!(asked(&log), Vec::<Range<usize>>::new());
    assert_eq!(RowSource::from(vec![7, 8]).built(), &[7, 8]);
}

#[test]
fn building_all_rows_asks_the_source_for_every_row_each_time() {
    let (source, log) = numbered(5);
    assert_eq!(source.build_all(), vec![0, 1, 2, 3, 4]);
    assert_eq!(source.build_all(), vec![0, 1, 2, 3, 4]);
    // Nothing is kept: the source is still a source.
    assert!(source.is_source() && source.built().is_empty());
    assert_eq!(asked(&log), vec![0..5, 0..5]);
    assert_eq!(RowSource::from(vec!['a']).build_all(), vec!['a']);
    let (empty, empty_log) = numbered(0);
    assert_eq!(empty.build_all(), Vec::<usize>::new());
    assert_eq!(asked(&empty_log), Vec::<Range<usize>>::new());
}

#[test]
fn a_find_builds_a_chunk_at_a_time_up_to_the_match() {
    let (source, log) = numbered(10_000);
    assert_eq!(source.find(|row| *row == 300), Some(300));
    assert_eq!(asked(&log), vec![0..FIND_CHUNK, FIND_CHUNK..2 * FIND_CHUNK]);
}

#[test]
fn a_find_without_a_match_builds_every_row_and_keeps_none() {
    let (source, log) = numbered(600);
    assert_eq!(source.find(|row| *row == 600), None);
    assert_eq!(
        asked(&log),
        vec![
            0..FIND_CHUNK,
            FIND_CHUNK..2 * FIND_CHUNK,
            2 * FIND_CHUNK..600
        ]
    );
    // The find kept nothing: the next read builds again.
    assert_eq!(source.into_range(0..1), vec![0]);
}

#[test]
fn a_find_in_built_rows_looks_through_them() {
    let rows = RowSource::from(vec!["a", "b", "c"]);
    assert_eq!(rows.find(|row| *row == "c"), Some(2));
    assert_eq!(rows.find(|row| *row == "z"), None);
}

#[test]
fn a_source_writes_the_same_json_as_its_rows_and_reads_back_as_built_rows() {
    let (source, _) = numbered(3);
    let json = serde_json::to_string(&source).expect("numbers write");
    assert_eq!(
        json,
        serde_json::to_string(&vec![0, 1, 2]).expect("numbers write")
    );
    let read: RowSource<usize> = serde_json::from_str(&json).expect("a list reads");
    assert!(!read.is_source());
    assert_eq!(read, RowSource::from(vec![0, 1, 2]));
}

#[test]
fn a_source_equals_only_a_copy_of_itself_and_compares_without_building() {
    let (source, log) = numbered(3);
    assert_eq!(source, source.clone());
    assert_ne!(source, RowSource::from(vec![0, 1, 2]));
    let (other, _) = numbered(3);
    assert_ne!(source, other, "another builder of the same rows");
    assert_eq!(asked(&log), Vec::<Range<usize>>::new());
    assert_eq!(RowSource::from(vec![1, 2]), RowSource::from(vec![1, 2]));
    assert_ne!(RowSource::from(vec![1, 2]), RowSource::from(vec![1]));
}

#[test]
fn a_clone_of_a_source_shares_its_builder() {
    let (source, log) = numbered(100);
    let copy = source.clone();
    assert_eq!(copy.into_range(10..12), vec![10, 11]);
    assert_eq!(source.into_range(50..51), vec![50]);
    assert_eq!(asked(&log), vec![10..12, 50..51]);
}

#[test]
fn a_source_prints_its_total_without_building_and_built_rows_print_them() {
    let (source, log) = numbered(100_000);
    assert_eq!(
        format!("{source:?}"),
        "RowSource { total: 100000, built: false, .. }"
    );
    assert_eq!(asked(&log), Vec::<Range<usize>>::new());
    assert_eq!(
        format!("{:?}", RowSource::from(vec![1, 2])),
        "RowSource { total: 2, built: true, rows: [1, 2] }"
    );
}

#[test]
fn rows_collect_into_built_rows() {
    let rows: RowSource<u8> = (1..=3).collect();
    assert_eq!(rows.built(), &[1, 2, 3]);
    assert!(RowSource::<u8>::default().is_empty());
}

// ---- a window over the rows -----------------------------------------------------------

#[test]
fn a_window_over_a_source_holds_no_row_until_it_reaches_for_one() {
    let (source, log) = numbered(1_000);
    let window = source.into_window();
    assert_eq!(window.total(), 1_000);
    assert_eq!(window.get(5), None);
    assert_eq!(asked(&log), Vec::<Range<usize>>::new());
}

#[test]
fn reaching_for_rows_builds_each_once_and_grows_the_window_both_ways() {
    let (source, log) = numbered(1_000);
    let mut window = source.into_window();
    window.reach(100..110);
    window.reach(105..115);
    window.reach(95..100);
    window.reach(96..114);
    assert_eq!(asked(&log), vec![100..110, 110..115, 95..100]);
    assert_eq!(window.get(94), None);
    assert_eq!(window.get(95), Some(&95));
    assert_eq!(window.get(114), Some(&114));
    assert_eq!(window.get(115), None);
}

#[test]
fn a_range_apart_from_the_window_replaces_it() {
    let (source, log) = numbered(1_000);
    let mut window = source.into_window();
    window.reach(10..20);
    window.reach(500..510);
    assert_eq!(asked(&log), vec![10..20, 500..510]);
    assert_eq!(window.get(15), None);
    assert_eq!(window.get(505), Some(&505));
}

#[test]
fn a_range_past_the_end_is_clamped_in_a_window() {
    let (source, log) = numbered(10);
    let mut window = source.into_window();
    window.reach(8..50);
    window.reach(12..20);
    assert_eq!(asked(&log), vec![8..10]);
    assert_eq!(window.get(9), Some(&9));
    assert_eq!(window.get(10), None);
}

#[test]
fn a_window_gives_the_held_rows_of_a_range() {
    let (source, _) = numbered(1_000);
    let mut window = source.into_window();
    window.reach(100..110);
    assert_eq!(window.into_range(95..103), vec![100, 101, 102]);
}

#[test]
fn a_window_over_built_rows_holds_all_of_them_and_builds_none() {
    let mut window = RowSource::from(vec!['a', 'b', 'c', 'd']).into_window();
    window.reach(0..4);
    assert_eq!(window.total(), 4);
    assert_eq!(window.get(2), Some(&'c'));
    assert_eq!(window.into_range(1..3), vec!['b', 'c']);
}
