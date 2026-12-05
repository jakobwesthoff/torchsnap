// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;

#[test]
fn every_routine_runs_and_the_changed_ones_are_named_in_order() {
    let mut file = Entries::from([
        ("mascotMode".to_owned(), json!("off")),
        ("gadgets.calculator.retentionDays".to_owned(), json!(30)),
    ]);

    let changed = run_all(&mut file);

    assert_eq!(changed, ["host_keys_0_16", "gadget_keys_0_16"]);
    assert_eq!(
        file,
        Entries::from([
            ("mascot_mode".to_owned(), json!("off")),
            ("gadgets.calculator.retention_days".to_owned(), json!(30)),
        ])
    );
}

#[test]
fn a_routine_that_found_nothing_is_not_named() {
    let mut file = Entries::from([("mascotMode".to_owned(), json!("off"))]);

    assert_eq!(run_all(&mut file), ["host_keys_0_16"]);
}

#[test]
fn a_file_without_old_keys_is_untouched() {
    let mut file = Entries::from([("mascot_mode".to_owned(), json!("off"))]);
    let before = file.clone();

    assert!(run_all(&mut file).is_empty());
    assert_eq!(file, before);
}

#[test]
fn renaming_a_missing_key_does_nothing() {
    let mut file = Entries::new();

    assert!(!rename_key(&mut file, "a", "b"));
    assert!(file.is_empty());
}
