// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Keystroke, OperatingSystem::Linux, OperatingSystem::Mac};

use super::*;
use crate::keys::host_os;

gpui::actions!(key_table_test, [First, Second]);

/// A binding as the keystroke it matches, its action and its context.
fn described(binding: &KeyBinding) -> (String, &'static str, Option<String>) {
    (
        binding.keystrokes()[0].inner().unparse(host_os()),
        binding.action().name(),
        binding.predicate().map(|predicate| predicate.to_string()),
    )
}

/// `source` as `described` shows a keystroke.
fn keystroke(source: &'static str) -> String {
    Keystroke::parse(source)
        .expect("the test names a valid keystroke")
        .unparse(host_os())
}

fn contexts(table: &KeyTable) -> Vec<Option<String>> {
    table
        .bindings(Mac)
        .iter()
        .map(|binding| described(binding).2)
        .collect()
}

// =========================================================
// Keys
// =========================================================

#[test]
fn a_key_for_all_systems_has_the_same_key_on_mac_and_linux() {
    let keys = all("enter");
    assert_eq!(keys.on(Mac), Some("enter"));
    assert_eq!(keys.on(Linux), Some("enter"));
}

#[test]
fn a_mac_key_alone_leaves_linux_without_a_key() {
    let keys = mac("cmd-c");
    assert_eq!(keys.on(Mac), Some("cmd-c"));
    assert_eq!(keys.on(Linux), None);
}

#[test]
fn a_linux_key_alone_leaves_mac_without_a_key() {
    let keys = linux("ctrl-c");
    assert_eq!(keys.on(Mac), None);
    assert_eq!(keys.on(Linux), Some("ctrl-c"));
}

#[test]
fn a_chain_gives_each_system_its_key_in_either_order() {
    let mac_first = mac("cmd-c").linux("ctrl-c");
    let linux_first = linux("ctrl-c").mac("cmd-c");
    assert_eq!(mac_first, linux_first);
    assert_eq!(mac_first.on(Mac), Some("cmd-c"));
    assert_eq!(mac_first.on(Linux), Some("ctrl-c"));
}

#[test]
#[should_panic(expected = "macOS key")]
fn a_second_mac_key_panics() {
    let _keys = mac("cmd-c").mac("cmd-x");
}

#[test]
#[should_panic(expected = "Linux key")]
fn a_linux_key_after_all_panics() {
    let _keys = all("enter").linux("ctrl-m");
}

// =========================================================
// KeyTable
// =========================================================

#[test]
fn bindings_leave_out_the_rows_without_a_key_on_the_system() {
    let table = KeyTable::new()
        .bind(mac("cmd-c"), First, Some("Field"))
        .bind(all("enter"), Second, None);

    let on_mac: Vec<_> = table.bindings(Mac).iter().map(described).collect();
    assert_eq!(
        on_mac,
        [
            (
                keystroke("cmd-c"),
                "key_table_test::First",
                Some("Field".to_owned())
            ),
            (keystroke("enter"), "key_table_test::Second", None),
        ]
    );
    let on_linux: Vec<_> = table.bindings(Linux).iter().map(described).collect();
    assert_eq!(
        on_linux,
        [(keystroke("enter"), "key_table_test::Second", None)]
    );
}

#[test]
fn key_of_finds_the_key_of_an_action_on_each_system() {
    let table = KeyTable::new()
        .bind(all("enter"), Second, None)
        .bind(mac("cmd-q"), First, None);
    assert_eq!(table.key_of::<First>(Mac), Some("cmd-q"));
    assert_eq!(table.key_of::<First>(Linux), None);
    assert_eq!(table.key_of::<Second>(Linux), Some("enter"));
}

#[test]
fn narrow_adds_the_condition_to_the_row_of_the_action_and_keys_only() {
    let table = KeyTable::new()
        .bind(mac("cmd-backspace"), First, Some("Field"))
        .bind(mac("ctrl-u"), First, Some("Field"))
        .bind(mac("cmd-backspace"), Second, Some("Field"))
        .narrow::<First>(mac("cmd-backspace"), "!slot_delete");
    assert_eq!(
        contexts(&table),
        [
            Some("Field && !slot_delete".to_owned()),
            Some("Field".to_owned()),
            Some("Field".to_owned()),
        ]
    );
}

#[test]
#[should_panic(expected = "narrows no row")]
fn narrow_panics_when_no_row_matches() {
    let _table = KeyTable::new()
        .bind(mac("cmd-backspace"), First, Some("Field"))
        .narrow::<Second>(mac("cmd-backspace"), "!slot_delete");
}

#[test]
fn append_keeps_the_rows_of_both_tables_in_order() {
    let table = KeyTable::new()
        .bind(all("tab"), First, Some("One"))
        .append(KeyTable::new().bind(all("enter"), Second, Some("Two")));
    assert_eq!(
        contexts(&table),
        [Some("One".to_owned()), Some("Two".to_owned())]
    );
}

// =========================================================
// The crate's own tables
// =========================================================

#[test]
fn every_table_of_the_crate_binds_each_keystroke_once_per_context_on_every_system() {
    let tables = [
        crate::text::text_field::keys(),
        crate::overlay::modal::keys(),
        crate::actions::focus_keys("Probe"),
    ];
    for os in [Mac, Linux] {
        // `KeyBinding::new` panics on a keystroke or context it cannot
        // parse, so building the bindings checks that every key parses.
        let mut seen = std::collections::BTreeMap::new();
        for binding in tables.iter().flat_map(|table| table.bindings(os)) {
            let (keystroke, action, context) = described(&binding);
            if let Some(earlier) = seen.insert((keystroke.clone(), context.clone()), action) {
                panic!("{keystroke} in {context:?} is bound to {earlier} and {action} on {os:?}");
            }
        }
    }
}
