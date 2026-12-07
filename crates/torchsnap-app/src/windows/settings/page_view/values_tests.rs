// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;
use torchsnap_core::settings::page::Test;

use super::*;

fn option(value: &str) -> ChoiceOption {
    ChoiceOption {
        value: value.to_owned(),
        label: value.to_uppercase(),
    }
}

#[test]
fn a_toggle_reads_a_boolean_and_anything_else_as_off() {
    assert!(read_toggle(Some(&json!(true))));
    assert!(!read_toggle(Some(&json!(false))));
    assert!(!read_toggle(Some(&json!("true"))));
    assert!(!read_toggle(None));
}

#[test]
fn a_slider_reads_inside_its_range_and_a_wrong_type_as_the_start() {
    assert_eq!(read_slider(Some(&json!(30)), 1.0, 365.0), 30.0);
    assert_eq!(read_slider(Some(&json!(2.5)), 1.0, 365.0), 2.5);
    assert_eq!(read_slider(Some(&json!(900)), 1.0, 365.0), 365.0);
    assert_eq!(read_slider(Some(&json!(-4)), 1.0, 365.0), 1.0);
    assert_eq!(read_slider(Some(&json!("30")), 1.0, 365.0), 1.0);
    assert_eq!(read_slider(None, 1.0, 365.0), 1.0);
}

#[test]
fn text_reads_a_string_and_anything_else_as_empty() {
    assert_eq!(read_text(Some(&json!("hello"))), "hello");
    assert_eq!(read_text(Some(&json!(4))), "");
    assert_eq!(read_text(None), "");
}

#[test]
fn a_number_shows_without_a_trailing_fraction() {
    assert_eq!(read_number_text(Some(&json!(5))), "5");
    assert_eq!(read_number_text(Some(&json!(5.0))), "5");
    assert_eq!(read_number_text(Some(&json!(2.5))), "2.5");
    assert_eq!(read_number_text(Some(&json!("5"))), "");
    assert_eq!(read_number_text(None), "");
}

#[test]
fn a_choice_shows_a_listed_value_and_otherwise_the_first_option() {
    let options = [option("off"), option("full"), option("sidekick")];
    assert_eq!(read_choice(Some(&json!("full")), &options), Some("full"));
    assert_eq!(read_choice(Some(&json!("gone")), &options), Some("off"));
    assert_eq!(read_choice(Some(&json!(3)), &options), Some("off"));
    assert_eq!(read_choice(None, &options), Some("off"));
    assert_eq!(read_choice(None, &[]), None);
}

#[test]
fn an_integer_slider_writes_a_json_integer() {
    assert_eq!(slider_value(30.0, true), json!(30));
    assert!(slider_value(30.0, true).is_i64());
    assert_eq!(slider_value(0.5, false), json!(0.5));
}

#[test]
fn a_number_draft_parses_inside_its_limits() {
    assert_eq!(parse_number(" 12 ", true, None, None), Ok(json!(12)));
    assert_eq!(parse_number("2.5", false, None, None), Ok(json!(2.5)));
    assert_eq!(
        parse_number("5", false, Some(1.0), Some(10.0)),
        Ok(json!(5.0))
    );
}

#[test]
fn a_number_draft_that_does_not_fit_says_why() {
    assert_eq!(
        parse_number("", true, None, None),
        Err("Enter a number.".to_owned())
    );
    assert_eq!(
        parse_number("abc", true, None, None),
        Err("Enter a number.".to_owned())
    );
    assert_eq!(
        parse_number("inf", false, None, None),
        Err("Enter a number.".to_owned())
    );
    assert_eq!(
        parse_number("2.5", true, None, None),
        Err("Enter a whole number.".to_owned())
    );
    assert_eq!(
        parse_number("0", true, Some(1.0), Some(10.0)),
        Err("Enter a number from 1 to 10.".to_owned())
    );
    assert_eq!(
        parse_number("11", true, Some(1.0), Some(10.0)),
        Err("Enter a number from 1 to 10.".to_owned())
    );
    assert_eq!(
        parse_number("0", true, Some(1.0), None),
        Err("Enter a number of 1 or more.".to_owned())
    );
    assert_eq!(
        parse_number("11", true, None, Some(10.0)),
        Err("Enter a number of 10 or less.".to_owned())
    );
}

fn condition(key: &str, test: Test) -> Condition {
    Condition {
        key: key.to_owned(),
        test,
    }
}

#[test]
fn no_conditions_hold_trivially() {
    assert!(all_hold(&[], |_| None));
}

#[test]
fn every_condition_must_hold() {
    let mode = json!("full");
    let sidekick = json!(false);
    let lookup = |key: &str| match key {
        "mode" => Some(&mode),
        "sidekick" => Some(&sidekick),
        _ => None,
    };
    let is_full = condition("mode", Test::Is(json!("full")));
    let not_sidekick = condition("sidekick", Test::IsNot(json!(true)));
    let is_off = condition("mode", Test::Is(json!("off")));
    assert!(all_hold(std::slice::from_ref(&is_full), lookup));
    assert!(all_hold(&[is_full.clone(), not_sidekick.clone()], lookup));
    assert!(!all_hold(&[is_full, not_sidekick, is_off], lookup));
}

#[test]
fn a_missing_value_fails_is_and_passes_is_not() {
    assert!(!all_hold(&[condition("x", Test::Is(json!(true)))], |_| {
        None
    }));
    assert!(all_hold(
        &[condition("x", Test::IsNot(json!(true)))],
        |_| None
    ));
}

// =========================================================
// File items
// =========================================================

fn picked(name: &str, size: u64, picked_at: i64) -> PickedFile {
    PickedFile {
        name: name.to_owned(),
        size,
        picked_at,
    }
}

#[test]
fn a_file_item_shows_the_name_of_the_stored_record_and_no_file_otherwise() {
    let record = json!({ "name": "de-en.txt", "size": 12, "picked_at": 5 });

    assert_eq!(read_file_name(Some(&record)), Some("de-en.txt"));
    for stored in [
        None,
        Some(json!("")),
        Some(json!("de-en.txt")),
        Some(json!(7)),
        Some(json!({ "size": 12 })),
        Some(json!({ "name": 3 })),
        Some(json!({ "name": "" })),
    ] {
        assert_eq!(read_file_name(stored.as_ref()), None, "{stored:?}");
    }
}

#[test]
fn a_pick_stores_its_name_size_and_time() {
    let record = pick_record(&picked("de-en.txt", 28_167_170, 1_700_000_000_123), None);

    assert_eq!(
        record,
        json!({ "name": "de-en.txt", "size": 28_167_170, "picked_at": 1_700_000_000_123_i64 })
    );
}

#[test]
fn the_same_file_picked_again_still_changes_the_stored_value() {
    let first = pick_record(&picked("de-en.txt", 10, 500), None);

    let again = pick_record(&picked("de-en.txt", 10, 500), Some(&first));
    let earlier = pick_record(&picked("de-en.txt", 10, 400), Some(&first));
    let later = pick_record(&picked("de-en.txt", 10, 900), Some(&first));

    assert_ne!(again, first);
    assert_eq!(again["picked_at"], 501, "one past the stored time");
    assert_eq!(earlier["picked_at"], 501, "a clock that went back");
    assert_eq!(later["picked_at"], 900, "a later pick keeps its own time");
}

#[test]
fn a_stored_value_that_is_no_record_does_not_move_the_time() {
    for stored in [
        json!(""),
        json!({ "name": "x" }),
        json!({ "picked_at": "soon" }),
    ] {
        let record = pick_record(&picked("a.txt", 1, 500), Some(&stored));
        assert_eq!(record["picked_at"], 500, "{stored}");
    }
}

#[test]
fn extensions_read_the_way_a_person_lists_them() {
    let list = |extensions: &[&str]| {
        extension_list(
            &extensions
                .iter()
                .map(|e| (*e).to_owned())
                .collect::<Vec<_>>(),
        )
    };

    assert_eq!(list(&["txt"]), ".txt");
    assert_eq!(list(&["txt", "gz"]), ".txt or .gz");
    assert_eq!(list(&["txt", "gz", "zip"]), ".txt, .gz or .zip");
}
