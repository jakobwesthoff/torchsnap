// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_bare_message_is_an_action_with_the_default_label() {
    let action: Action<&str> = "copy-url".into();
    assert_eq!(action, Action::new("copy-url"));
    assert_eq!(action.label, None);
}

#[test]
fn labeled_sets_the_label() {
    assert_eq!(
        Action::labeled("Copy URL", 1).label.as_deref(),
        Some("Copy URL")
    );
}

#[test]
fn labeled_cleans_and_cuts_the_label_to_a_line() {
    let label = Action::labeled("Co\u{7}py\u{202e} URL", 1).label;
    assert_eq!(label.as_deref(), Some("Copy URL"));

    let long = "x".repeat(300);
    let cut = Action::labeled(long, 1).label.expect("a label");
    assert_eq!(cut.chars().count(), crate::text::MAX_LINE_GRAPHEMES);
    assert!(cut.ends_with('…'));
}

#[test]
fn iter_lists_filled_slots_in_slot_order() {
    let actions = Actions::new()
        .open_settings(5)
        .copy(Action::labeled("Copy", 3))
        .primary("Open", 1)
        .delete(4)
        .secondary("More", 2)
        .reveal(Action::new(6));
    let slots: Vec<(Slot, i32)> = actions
        .iter()
        .map(|(slot, action)| (slot, action.command))
        .collect();
    assert_eq!(
        slots,
        [
            (Slot::Primary, 1),
            (Slot::Secondary, 2),
            (Slot::Copy, 3),
            (Slot::Reveal, 6),
            (Slot::Delete, 4),
            (Slot::OpenSettings, 5),
        ]
    );
}

#[test]
fn a_second_call_replaces_the_first() {
    let actions = Actions::new().primary("A", 1).primary("B", 2);
    assert_eq!(actions.primary, Some(Action::labeled("B", 2)));
}

#[test]
fn an_empty_set_needs_no_default_command() {
    struct NoDefault;
    let actions: Actions<NoDefault> = Actions::new();
    assert_eq!(actions.iter().count(), 0);
}

#[test]
fn a_set_is_empty_until_a_slot_is_filled() {
    let empty: Actions<i32> = Actions::new();
    assert!(empty.is_empty());
    assert!(!Actions::new().open_settings(1).is_empty());
}

#[test]
fn a_slots_wire_name_is_the_key_of_its_field() {
    let actions = Actions::new()
        .primary("Open", 1)
        .secondary("More", 2)
        .copy(3)
        .reveal(4)
        .delete(5)
        .open_settings(6);
    let json = serde_json::to_value(&actions).expect("actions of numbers serialize");
    let mut keys: Vec<&str> = json
        .as_object()
        .expect("actions serialize as an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    let mut names: Vec<&str> = actions.iter().map(|(slot, _)| slot.wire_name()).collect();
    names.sort_unstable();
    assert_eq!(keys, names);
    assert!(names.contains(&"open_settings"), "{names:?}");
}
