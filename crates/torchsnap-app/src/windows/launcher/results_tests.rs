// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::ports::launcher::ResultSource;
use crate::test_support::hits;
use crate::test_support::ids::gid;

fn entry(source: &str, id: &str, score: u32) -> SourcedEntry {
    SourcedEntry {
        source: gid(source),
        id: id.into(),
        title: id.into(),
        subtitle: None,
        icon: None,
        score,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: Vec::new(),
    }
}

/// The batch key of `name`: the catalog's, or the gadget's of that id.
fn source(name: &str) -> ResultSource {
    match name {
        "catalog" => ResultSource::Catalog,
        id => ResultSource::Gadget { id: gid(id) },
    }
}

fn apply(set: &mut ResultSet, source: ResultSource, rows: Vec<SourcedEntry>) {
    set.apply_batch(source, hits::answered(rows), |_, _| true);
}

/// Keeps the selection of `list` on `previous`, as the launcher does after
/// a batch.
fn keep(list: &mut ListState, previous: &SourcedEntry, set: &ResultSet) {
    let found = set.position(&previous.source, &previous.id);
    list.keep_entry_after_merge(found, set.len());
}

fn ids(set: &ResultSet) -> Vec<String> {
    set.rows()
        .map(|entry| entry.id.as_str().to_owned())
        .collect()
}

fn filled(count: usize) -> Vec<SourcedEntry> {
    (0..count)
        .map(|index| entry("apps", &format!("{index:02}"), 1000 - index as u32))
        .collect()
}

#[test]
fn a_gadget_named_catalog_adds_its_rows_beside_the_catalogs() {
    let mut set = ResultSet::default();

    apply(
        &mut set,
        source("catalog"),
        vec![entry("apps", "safari", 10)],
    );
    apply(
        &mut set,
        ResultSource::Gadget { id: gid("catalog") },
        vec![entry("catalog", "mine", 5)],
    );

    assert_eq!(ids(&set), ["safari", "mine"]);
}

#[test]
fn sorts_by_score_then_gadget_then_arrival() {
    let mut set = ResultSet::default();
    // The catalog batch in the host's order: score, gadget id, entry id.
    apply(
        &mut set,
        source("catalog"),
        vec![
            entry("z", "z", 9),
            entry("a", "b", 5),
            entry("a", "y", 5),
            entry("b", "x", 5),
        ],
    );
    apply(
        &mut set,
        source("b"),
        vec![entry("b", "c", 9), entry("b", "a", 5)],
    );
    assert_eq!(ids(&set), ["c", "z", "b", "y", "x", "a"]);
}

#[test]
fn gadget_ids_compare_in_code_point_order() {
    let mut set = ResultSet::default();
    apply(&mut set, source("ab"), vec![entry("ab", "one", 1)]);
    apply(&mut set, source("a-z"), vec![entry("a-z", "two", 1)]);
    assert_eq!(ids(&set), ["two", "one"]);
}

#[test]
fn rows_of_equal_score_and_gadget_compare_by_batch_then_by_row() {
    let mut set = ResultSet::default();
    apply(&mut set, source("catalog"), vec![entry("g", "zeta", 0)]);
    apply(
        &mut set,
        source("g"),
        vec![entry("g", "beta", 0), entry("g", "alpha", 0)],
    );
    assert_eq!(ids(&set), ["zeta", "beta", "alpha"]);

    // A batch that replaces its source keeps its place.
    apply(&mut set, source("catalog"), vec![entry("g", "omega", 0)]);
    assert_eq!(ids(&set), ["omega", "beta", "alpha"]);
}

#[test]
fn one_sources_rows_of_equal_score_keep_the_order_they_came_in() {
    let mut set = ResultSet::default();
    apply(
        &mut set,
        source("s"),
        vec![entry("s", "zeta", 0), entry("s", "alpha", 0)],
    );
    assert_eq!(ids(&set), ["zeta", "alpha"]);
}

#[test]
fn a_gadgets_later_batch_follows_its_earlier_one_at_equal_score() {
    let mut set = ResultSet::default();
    apply(&mut set, source("catalog"), vec![entry("apps", "zeta", 5)]);
    apply(&mut set, source("apps"), vec![entry("apps", "alpha", 5)]);
    assert_eq!(ids(&set), ["zeta", "alpha"]);
}

#[test]
fn a_replaced_batch_keeps_its_place_among_equal_scores() {
    let mut set = ResultSet::default();
    apply(&mut set, source("one"), vec![entry("g", "x", 0)]);
    apply(&mut set, source("two"), vec![entry("g", "a", 0)]);
    apply(&mut set, source("one"), vec![entry("g", "y", 0)]);
    assert_eq!(ids(&set), ["y", "a"]);
}

#[test]
fn a_batch_that_comes_back_after_its_eviction_goes_last_among_equal_scores() {
    let mut set = ResultSet::default();
    apply(&mut set, source("one"), vec![entry("g", "x", 0)]);
    apply(&mut set, source("two"), vec![entry("g", "a", 0)]);
    apply(&mut set, source("one"), Vec::new());
    apply(&mut set, source("one"), vec![entry("g", "y", 0)]);
    assert_eq!(ids(&set), ["a", "y"]);
}

#[test]
fn a_batch_replaces_its_source_and_keeps_the_others() {
    let mut set = ResultSet::default();
    apply(
        &mut set,
        source("catalog"),
        vec![entry("apps", "safari", 10)],
    );
    apply(&mut set, source("calc"), vec![entry("calc", "1", 5)]);
    apply(&mut set, source("calc"), vec![entry("calc", "2", 20)]);
    assert_eq!(ids(&set), ["2", "safari"]);
}

#[test]
fn an_empty_batch_evicts_its_source() {
    let mut set = ResultSet::default();
    apply(
        &mut set,
        source("catalog"),
        vec![entry("apps", "safari", 10)],
    );
    apply(&mut set, source("calc"), vec![entry("calc", "1", 5)]);
    apply(&mut set, source("calc"), Vec::new());
    assert_eq!(ids(&set), ["safari"]);
    apply(&mut set, source("unknown"), Vec::new());
    assert_eq!(set.len(), 1);
    set.clear();
    assert!(set.is_empty());
}

#[test]
fn arrows_clamp_without_wrapping() {
    let mut list = ListState::default();
    list.move_by(-1, 3);
    assert_eq!(list.selected(), 0);
    list.move_by(1, 3);
    list.move_by(1, 3);
    list.move_by(1, 3);
    assert_eq!(list.selected(), 2);
}

#[test]
fn moving_in_an_empty_list_does_nothing() {
    let mut list = ListState::default();
    list.move_by(1, 0);
    assert_eq!(list, ListState::default());
    assert_eq!(list.visible(0), 0..0);
}

#[test]
fn page_keys_jump_eight_rows_and_clamp() {
    let mut list = ListState::default();
    list.move_by(PAGE_SIZE as isize, 20);
    assert_eq!(list.selected(), 8);
    list.move_by(PAGE_SIZE as isize, 20);
    list.move_by(PAGE_SIZE as isize, 20);
    assert_eq!(list.selected(), 19);
    list.move_by(-(PAGE_SIZE as isize), 20);
    assert_eq!(list.selected(), 11);
}

#[test]
fn a_smaller_page_shows_fewer_rows_and_scrolls_the_rest() {
    let mut list = ListState::default();
    list.set_page_size(3, 10);
    assert_eq!(list.visible(10), 0..3);
    list.move_by(3, 10);
    assert_eq!((list.selected(), list.visible(10)), (3, 1..4));
    // A page key moves by the page, not by eight.
    list.move_by(list.page_size() as isize, 10);
    assert_eq!((list.selected(), list.visible(10)), (6, 4..7));
    assert!(list.wheel(1, 10));
    assert_eq!(list.visible(10), 5..8);
    assert_eq!(list.selected(), 7);
}

#[test]
fn shrinking_the_page_keeps_the_selection_visible() {
    let mut list = ListState::default();
    list.move_by(7, 20);
    list.set_page_size(4, 20);
    assert_eq!((list.selected(), list.visible(20)), (7, 4..8));
    list.set_page_size(0, 20);
    assert_eq!(list.page_size(), 1);
    assert_eq!(list.visible(20), 7..8);
    list.set_page_size(100, 20);
    assert_eq!(list.page_size(), PAGE_SIZE);
}

#[test]
fn the_window_follows_the_selection_with_minimal_movement() {
    let mut list = ListState::default();
    for _ in 0..7 {
        list.move_by(1, 20);
    }
    assert_eq!((list.selected(), list.window_start), (7, 0));
    list.move_by(1, 20);
    assert_eq!((list.selected(), list.window_start), (8, 1));
    assert_eq!(list.visible(20), 1..9);
    // Moving back up inside the window leaves the window alone.
    list.move_by(-3, 20);
    assert_eq!((list.selected(), list.window_start), (5, 1));
    list.move_by(-5, 20);
    assert_eq!((list.selected(), list.window_start), (0, 0));
}

#[test]
fn the_window_is_short_when_the_list_is() {
    let list = ListState::default();
    assert_eq!(list.visible(3), 0..3);
}

#[test]
fn hover_selects_inside_the_list_only() {
    let mut list = ListState::default();
    list.select(4, 6);
    assert_eq!(list.selected(), 4);
    list.select(6, 6);
    assert_eq!(list.selected(), 4);
}

#[test]
fn the_pointer_selects_a_row_it_arrives_on_once() {
    let mut gate = HoverGate::default();
    assert!(gate.follows(Hovered::Row(2), (10.0, 120.0)));
    // Moving inside the same row leaves a selection made by keys alone.
    assert!(!gate.follows(Hovered::Row(2), (11.0, 121.0)));
    assert!(gate.follows(Hovered::Row(3), (11.0, 180.0)));
}

#[test]
fn an_event_that_does_not_move_the_pointer_selects_nothing() {
    let mut gate = HoverGate::default();
    assert!(gate.follows(Hovered::Row(1), (10.0, 60.0)));
    assert!(!gate.follows(Hovered::Row(2), (10.0, 60.0)));
}

#[test]
fn new_rows_under_the_pointer_can_be_selected_after_a_move() {
    let mut gate = HoverGate::default();
    assert!(gate.follows(Hovered::Row(2), (10.0, 120.0)));
    gate.rows_changed();
    assert!(gate.follows(Hovered::Row(2), (11.0, 121.0)));
}

#[test]
fn the_inline_view_is_a_target_of_its_own() {
    let mut gate = HoverGate::default();
    assert!(gate.follows(Hovered::Inline, (10.0, 20.0)));
    assert!(!gate.follows(Hovered::Inline, (11.0, 21.0)));
    // Row 0 is a different target from the inline view above it.
    assert!(gate.follows(Hovered::Row(0), (11.0, 90.0)));
    assert!(gate.follows(Hovered::Inline, (11.0, 20.0)));
}

#[test]
fn scrolling_moves_the_window_and_leaves_the_selection() {
    let mut list = ListState::default();
    assert!(list.scroll(1, 12));
    assert!(list.scroll(1, 12));
    assert_eq!((list.selected(), list.visible(12)), (0, 2..10));
    assert!(list.scroll(-1, 12));
    assert_eq!((list.selected(), list.visible(12)), (0, 1..9));
    assert!(!list.scroll(0, 12));
    let mut fitting = ListState::default();
    assert!(
        !fitting.scroll(1, PAGE_SIZE),
        "a list that fits does not scroll"
    );
}

#[test]
fn a_page_that_keeps_its_size_leaves_a_scrolled_window_alone() {
    let mut list = ListState::default();
    list.scroll(1, 12);
    list.scroll(1, 12);
    list.set_page_size(PAGE_SIZE, 12);
    assert_eq!(list.visible(12), 2..10);
    // Fewer rows than the window reaches pull it back.
    list.set_page_size(PAGE_SIZE, 9);
    assert_eq!(list.visible(9), 1..9);
}

#[test]
fn selecting_the_first_row_shows_the_list_from_the_top() {
    let mut list = ListState::default();
    list.set_page_size(3, 10);
    list.move_by(6, 10);
    list.select_first();
    assert_eq!((list.selected(), list.visible(10)), (0, 0..3));
    assert_eq!(list.page_size(), 3);
}

#[test]
fn the_wheel_shifts_window_and_selection_together() {
    let mut list = ListState::default();
    list.move_by(2, 12);
    assert!(list.wheel(1, 12));
    assert_eq!((list.selected(), list.window_start), (3, 1));
    assert!(list.wheel(-1, 12));
    assert_eq!((list.selected(), list.window_start), (2, 0));
}

#[test]
fn the_wheel_moves_several_rows_at_once_up_to_the_ends() {
    let mut list = ListState::default();
    list.move_by(2, 12);
    assert!(list.wheel(3, 12));
    assert_eq!((list.selected(), list.window_start), (5, 3));
    // The window stops at row 4, the last that fills a page of 8.
    assert!(list.wheel(10, 12));
    assert_eq!((list.selected(), list.window_start), (6, 4));
    assert!(list.wheel(-10, 12));
    assert_eq!((list.selected(), list.window_start), (2, 0));
}

#[test]
fn scrolling_moves_several_rows_at_once_and_leaves_the_selection() {
    let mut list = ListState::default();
    assert!(list.scroll(3, 12));
    assert_eq!((list.selected(), list.visible(12)), (0, 3..11));
    assert!(list.scroll(isize::MAX, 12));
    assert_eq!(list.visible(12), 4..12);
}

#[test]
fn the_wheel_stops_at_both_ends() {
    let mut list = ListState::default();
    assert!(!list.wheel(-1, 12));
    for _ in 0..4 {
        assert!(list.wheel(1, 12));
    }
    assert!(!list.wheel(1, 12));
    assert_eq!(list.window_start, 4);
    assert!(!list.wheel(0, 12));
}

#[test]
fn the_wheel_does_nothing_on_a_list_that_fits() {
    let mut list = ListState::default();
    assert!(!list.wheel(1, PAGE_SIZE));
}

#[test]
fn a_moved_selection_stays_on_its_entry_after_a_late_batch() {
    let mut set = ResultSet::default();
    apply(&mut set, source("catalog"), filled(3));
    let mut list = ListState::default();
    list.move_by(1, set.len());
    let previous = set.row(1).expect("the row is listed");

    apply(&mut set, source("late"), vec![entry("late", "top", 5000)]);
    keep(&mut list, &previous, &set);
    assert_eq!(
        set.row(list.selected()).expect("the row is listed").id,
        previous.id
    );
    assert_eq!(list.selected(), 2);
}

#[test]
fn a_moved_selection_follows_its_row_when_a_refresh_puts_a_row_above_it() {
    let mut set = ResultSet::default();
    apply(
        &mut set,
        source("s"),
        vec![
            entry("g", "zeta", 0),
            entry("g", "alpha", 0),
            entry("g", "mu", 0),
        ],
    );
    let mut list = ListState::default();
    list.move_by(1, set.len());
    let previous = set.row(1).expect("the row is listed");

    apply(
        &mut set,
        source("s"),
        vec![
            entry("g", "new", 0),
            entry("g", "zeta", 0),
            entry("g", "alpha", 0),
            entry("g", "mu", 0),
        ],
    );
    keep(&mut list, &previous, &set);
    assert_eq!(ids(&set), ["new", "zeta", "alpha", "mu"]);
    assert_eq!(
        set.row(list.selected()).expect("the row is listed").id,
        "alpha"
    );
}

#[test]
fn a_moved_selection_follows_its_row_when_a_refresh_changes_its_score() {
    let mut set = ResultSet::default();
    apply(&mut set, source("catalog"), filled(3));
    let mut list = ListState::default();
    list.move_by(2, set.len());
    let previous = set.row(2).expect("the row is listed");

    let mut refreshed = filled(3);
    refreshed[2].score = 1001;
    apply(&mut set, source("catalog"), refreshed);
    keep(&mut list, &previous, &set);
    assert_eq!(ids(&set), ["02", "00", "01"]);
    assert_eq!(
        set.row(list.selected()).expect("the row is listed").id,
        "02"
    );
}

#[test]
fn a_selection_at_the_top_stays_at_the_top_after_a_late_batch() {
    let mut set = ResultSet::default();
    apply(&mut set, source("catalog"), filled(3));
    let mut list = ListState::default();
    let previous = set.row(0).expect("the row is listed");

    apply(&mut set, source("late"), vec![entry("late", "top", 5000)]);
    keep(&mut list, &previous, &set);
    assert_eq!(list.selected(), 0);
    assert_eq!(set.row(0).expect("the row is listed").id, "top");
}

#[test]
fn a_selection_whose_entry_left_keeps_its_index_within_bounds() {
    let mut set = ResultSet::default();
    apply(&mut set, source("catalog"), filled(10));
    let mut list = ListState::default();
    list.move_by(9, set.len());
    let previous = set.row(9).expect("the row is listed");

    apply(&mut set, source("catalog"), filled(4));
    keep(&mut list, &previous, &set);
    assert_eq!(list.selected(), 3);
    assert_eq!(list.window_start, 0);
}

#[test]
fn a_batch_shows_the_rows_it_keeps_and_one_without_any_removes_its_source() {
    let mut set = ResultSet::default();
    let batch = |ids: &[&str]| hits::answered(ids.iter().map(|id| entry("g", id, 1)).collect());

    set.apply_batch(source("g"), batch(&["one", "two", "three"]), |_, id| {
        id.as_str() != "two"
    });
    assert_eq!(ids(&set), ["one", "three"]);
    assert_eq!(set.position(&gid("g"), &"three".into()), Some(1));
    assert_eq!(set.position(&gid("g"), &"two".into()), None);
    assert_eq!(set.row(2), None);

    set.apply_batch(source("g"), batch(&["two"]), |_, _| false);
    assert!(set.is_empty());
}
