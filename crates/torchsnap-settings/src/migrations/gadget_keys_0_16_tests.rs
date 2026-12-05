// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;

fn entries(pairs: &[(&str, serde_json::Value)]) -> Entries {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

#[test]
fn the_bundled_gadgets_keys_of_0_16_move_to_snake_case() {
    let mut file = entries(&[
        ("gadgets.calculator.heuristicEnabled", json!(false)),
        ("gadgets.calculator.historyEnabled", json!(true)),
        ("gadgets.calculator.retentionDays", json!(30)),
        ("gadgets.clipboard-manager.retentionDays", json!(7)),
        (
            "gadgets.clipboard-manager.bringToFrontOnPaste",
            json!(false),
        ),
        ("gadgets.zerotier.manualToken", json!("secret")),
    ]);

    assert!(run(&mut file));

    assert_eq!(
        file,
        entries(&[
            ("gadgets.calculator.heuristic_enabled", json!(false)),
            ("gadgets.calculator.history_enabled", json!(true)),
            ("gadgets.calculator.retention_days", json!(30)),
            ("gadgets.clipboard-manager.retention_days", json!(7)),
            (
                "gadgets.clipboard-manager.bring_to_front_on_paste",
                json!(false)
            ),
            ("gadgets.zerotier.manual_token", json!("secret")),
        ])
    );
}

#[test]
fn a_migrated_file_is_left_alone() {
    let mut file = entries(&[
        ("gadgets.calculator.retention_days", json!(30)),
        (
            "gadgets.clipboard-manager.shortcut.open-clipboard",
            json!("CmdOrCtrl+Shift+V"),
        ),
        ("enabled.calculator", json!(true)),
    ]);
    let before = file.clone();

    assert!(!run(&mut file));

    assert_eq!(file, before);
}

#[test]
fn a_key_of_another_gadget_keeps_its_name() {
    let mut file = entries(&[
        ("gadgets.weather.retentionDays", json!(3)),
        ("gadgets.calculator.manualToken", json!("not zerotier's")),
        ("calculator.retentionDays", json!(1)),
    ]);
    let before = file.clone();

    assert!(!run(&mut file));

    assert_eq!(file, before);
}

#[test]
fn a_value_already_stored_under_the_new_name_wins() {
    let mut file = entries(&[
        ("gadgets.calculator.retentionDays", json!(30)),
        ("gadgets.calculator.retention_days", json!(90)),
    ]);

    assert!(run(&mut file));

    assert_eq!(
        file,
        entries(&[("gadgets.calculator.retention_days", json!(90))])
    );
}
