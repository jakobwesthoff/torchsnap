// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn options() -> Vec<SelectOption> {
    ["error", "warn", "info", "debug"]
        .into_iter()
        .map(|value| SelectOption::new(value, value.to_uppercase()))
        .collect()
}

fn values(list: &[&'static str]) -> Vec<SharedString> {
    list.iter()
        .map(|value| SharedString::from(*value))
        .collect()
}

#[test]
fn next_and_previous_move_one_row() {
    assert_eq!(step(1, 4, HighlightMove::Next), 2);
    assert_eq!(step(2, 4, HighlightMove::Previous), 1);
}

#[test]
fn the_highlight_stops_at_both_ends() {
    assert_eq!(step(3, 4, HighlightMove::Next), 3);
    assert_eq!(step(0, 4, HighlightMove::Previous), 0);
}

#[test]
fn first_and_last_jump_to_the_ends() {
    assert_eq!(step(2, 4, HighlightMove::First), 0);
    assert_eq!(step(1, 4, HighlightMove::Last), 3);
}

#[test]
fn an_empty_list_keeps_the_highlight_at_zero() {
    for key in [
        HighlightMove::Previous,
        HighlightMove::Next,
        HighlightMove::First,
        HighlightMove::Last,
    ] {
        assert_eq!(step(0, 0, key), 0, "{key:?}");
    }
}

#[test]
fn a_highlight_past_a_shrunk_list_comes_back_inside() {
    assert_eq!(step(9, 4, HighlightMove::Next), 3);
    assert_eq!(step(9, 4, HighlightMove::Previous), 2);
}

#[test]
fn toggling_adds_in_option_order() {
    let selected = values(&["debug"]);
    let now = toggled(&options(), &selected, &"error".into());
    assert_eq!(now, values(&["error", "debug"]));
}

#[test]
fn toggling_a_selected_value_removes_it() {
    let selected = values(&["error", "debug"]);
    let now = toggled(&options(), &selected, &"error".into());
    assert_eq!(now, values(&["debug"]));
}

#[test]
fn toggling_the_last_selected_value_leaves_nothing() {
    let now = toggled(&options(), &values(&["info"]), &"info".into());
    assert!(now.is_empty());
}

#[test]
fn values_that_are_no_option_are_dropped() {
    let now = toggled(&options(), &values(&["gone"]), &"warn".into());
    assert_eq!(now, values(&["warn"]));
    let now = toggled(&options(), &[], &"unknown".into());
    assert!(now.is_empty());
}

#[test]
fn the_trigger_shows_the_placeholder_while_nothing_is_selected() {
    let text = trigger_text(&options(), &[], &"Any level".into(), None);
    assert_eq!(text, "Any level");
}

#[test]
fn the_trigger_shows_the_label_of_one_selected_value() {
    let text = trigger_text(&options(), &values(&["warn"]), &"Any level".into(), None);
    assert_eq!(text, "WARN");
}

#[test]
fn the_trigger_counts_several_selected_values() {
    let text = trigger_text(&options(), &values(&["warn", "info"]), &"Any".into(), None);
    assert_eq!(text, "2 selected");
}

#[test]
fn a_summary_replaces_the_label_and_the_count_while_a_value_is_selected() {
    let summary = SharedString::from("All levels");
    for selected in [&["warn"][..], &["warn", "info"][..]] {
        let text = trigger_text(&options(), &values(selected), &"Any".into(), Some(&summary));
        assert_eq!(text, "All levels");
    }
    assert_eq!(
        chosen_text(&options(), &values(&["warn"]), Some(&summary)),
        Some("All levels".into())
    );
}

#[test]
fn a_summary_never_hides_the_placeholder_of_an_empty_selection() {
    let summary = SharedString::from("All levels");
    let text = trigger_text(&options(), &[], &"Any".into(), Some(&summary));
    assert_eq!(text, "Any");
    assert_eq!(chosen_text(&options(), &[], Some(&summary)), None);
}

#[test]
fn a_selected_value_without_an_option_counts_as_nothing_selected() {
    let text = trigger_text(&options(), &values(&["gone"]), &"Any level".into(), None);
    assert_eq!(text, "Any level");
}

#[test]
fn the_list_opens_on_the_first_selected_row() {
    assert_eq!(initial_highlight(&options(), &values(&["info", "warn"])), 1);
    assert_eq!(initial_highlight(&options(), &values(&["debug"])), 3);
}

#[test]
fn the_list_opens_on_the_first_row_without_a_selection() {
    assert_eq!(initial_highlight(&options(), &[]), 0);
    assert_eq!(initial_highlight(&options(), &values(&["gone"])), 0);
}
