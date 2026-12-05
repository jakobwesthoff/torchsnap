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
fn every_host_key_of_0_16_moves_to_its_snake_case_name() {
    let mut file = entries(&[
        ("globalShortcut", json!("Alt+Space")),
        ("controlChannel.enabled", json!(true)),
        ("mascotMode", json!("sidekick")),
        ("randomMascots", json!(false)),
        ("showNsfwMascots", json!(true)),
        ("showInDock", json!(true)),
        ("websiteMetadata.cacheTtlDays", json!(14)),
        ("updates.automaticChecks", json!(true)),
        ("updates.lastCheck", json!(1_763_200_000)),
        ("updates.skippedVersion", json!("0.17.0")),
        ("launcher.confirmDestructive", json!(false)),
        ("logFile.level", json!("debug")),
        ("welcome.seenRevision", json!(2)),
        ("devConsole.enabled", json!(true)),
    ]);

    assert!(run(&mut file));

    assert_eq!(
        file,
        entries(&[
            ("global_shortcut", json!("Alt+Space")),
            ("control_channel.enabled", json!(true)),
            ("mascot_mode", json!("sidekick")),
            ("random_mascots", json!(false)),
            ("show_nsfw_mascots", json!(true)),
            ("show_in_dock", json!(true)),
            ("website_metadata.cache_ttl_days", json!(14)),
            ("updates.automatic_checks", json!(true)),
            ("updates.last_check", json!(1_763_200_000)),
            ("updates.skipped_version", json!("0.17.0")),
            ("launcher.confirm_destructive", json!(false)),
            ("log_file.level", json!("debug")),
            ("welcome.seen_revision", json!(2)),
            ("dev_console.enabled", json!(true)),
        ])
    );
}

#[test]
fn a_migrated_file_is_left_alone() {
    let mut file = entries(&[
        ("global_shortcut", json!("Alt+Space")),
        ("updates.last_check", json!(5)),
        ("frecency.enabled", json!(true)),
    ]);
    let before = file.clone();

    assert!(!run(&mut file));

    assert_eq!(file, before);
}

#[test]
fn keys_that_never_changed_name_stay() {
    let mut file = entries(&[
        ("frecency.enabled", json!(false)),
        ("enabled.calculator", json!(true)),
        ("gadgets.calculator.retentionDays", json!(30)),
        ("mascotMode", json!("off")),
    ]);

    assert!(run(&mut file));

    assert_eq!(
        file,
        entries(&[
            ("frecency.enabled", json!(false)),
            ("enabled.calculator", json!(true)),
            ("gadgets.calculator.retentionDays", json!(30)),
            ("mascot_mode", json!("off")),
        ])
    );
}

#[test]
fn a_value_already_stored_under_the_new_name_wins() {
    let mut file = entries(&[
        ("mascotMode", json!("off")),
        ("mascot_mode", json!("center")),
    ]);

    assert!(run(&mut file));

    assert_eq!(file, entries(&[("mascot_mode", json!("center"))]));
}

#[test]
fn a_null_value_moves_like_any_other() {
    let mut file = entries(&[("updates.skippedVersion", json!(null))]);

    assert!(run(&mut file));

    assert_eq!(file, entries(&[("updates.skipped_version", json!(null))]));
}

#[test]
fn running_twice_changes_nothing_the_second_time() {
    let mut file = entries(&[("showInDock", json!(true))]);

    assert!(run(&mut file));
    assert!(!run(&mut file));
}
