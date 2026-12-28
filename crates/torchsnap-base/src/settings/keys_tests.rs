// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::settings::{Durability, FileSettingsStore, SettingsStore};

#[test]
fn a_missing_or_null_value_reads_as_the_default() {
    assert_eq!(read::<FrecencyEnabled>(None), Ok(true));
    assert_eq!(read::<FrecencyEnabled>(Some(&Value::Null)), Ok(true));
    assert_eq!(read::<UpdatesAutomaticChecks>(None), Ok(None));
}

#[test]
fn the_view_trace_is_off_until_the_user_turns_it_on() {
    assert_eq!(ControlChannelViewTrace::KEY, "control_channel.view_trace");
    assert_eq!(read::<ControlChannelViewTrace>(None), Ok(false));
    assert_eq!(
        read::<ControlChannelViewTrace>(Some(&json!(true))),
        Ok(true)
    );
}

#[test]
fn the_app_stays_out_of_the_dock_until_the_user_asks() {
    assert_eq!(read::<ShowInDock>(None), Ok(false));
    assert_eq!(read::<ShowInDock>(Some(&Value::Null)), Ok(false));
}

#[test]
fn a_stored_show_in_dock_is_read_back() {
    assert_eq!(read::<ShowInDock>(Some(&json!(true))), Ok(true));
    assert_eq!(read::<ShowInDock>(Some(&json!(false))), Ok(false));
    assert_eq!(to_stored::<ShowInDock>(&true), json!(true));
}

#[test]
fn a_show_in_dock_of_the_wrong_type_reads_as_off_and_is_reported() {
    let (value, wrong) = read::<ShowInDock>(Some(&json!("yes"))).expect_err("a string");
    assert!(!value);
    assert_eq!(
        wrong,
        WrongType {
            key: "show_in_dock",
            found: json!("yes"),
        }
    );
}

#[test]
fn the_log_file_level_defaults_to_warn_and_reads_what_is_stored() {
    assert_eq!(read::<LogFileLevel>(None), Ok(FileLevel::Warn));
    for level in FileLevel::ALL {
        let stored = to_stored::<LogFileLevel>(&level);
        assert_eq!(stored, json!(level.label()));
        assert_eq!(read::<LogFileLevel>(Some(&stored)), Ok(level));
    }
}

#[test]
fn off_is_a_log_file_level_stored_as_the_word_off() {
    assert_eq!(to_stored::<LogFileLevel>(&FileLevel::Off), json!("off"));
    assert_eq!(
        read::<LogFileLevel>(Some(&json!("off"))),
        Ok(FileLevel::Off)
    );
    assert_eq!(FileLevel::Off.label(), "off");
    assert!(FileLevel::ALL.contains(&FileLevel::Off));
}

#[test]
fn only_off_has_no_console_level() {
    use crate::console::Level;
    assert_eq!(FileLevel::Off.level(), None);
    for level in Level::ALL {
        assert_eq!(FileLevel::from(level).level(), Some(level), "{level:?}");
    }
}

#[test]
fn a_log_file_level_nobody_knows_reads_as_warn_and_is_reported() {
    for bad in [json!("verbose"), json!("Debug"), json!(3), json!(true)] {
        let (value, wrong) = read::<LogFileLevel>(Some(&bad)).expect_err("a bad level");
        assert_eq!(value, FileLevel::Warn);
        assert_eq!(wrong.key, "log_file.level");
        assert_eq!(wrong.found, bad);
    }
}

#[test]
fn destructive_actions_run_without_asking_until_the_user_turns_it_on() {
    assert_eq!(read::<ConfirmDestructive>(None), Ok(false));
    assert_eq!(read::<ConfirmDestructive>(Some(&json!(true))), Ok(true));
    let (value, wrong) = read::<ConfirmDestructive>(Some(&json!("yes"))).expect_err("not a bool");
    assert!(!value);
    assert_eq!(wrong.key, "launcher.confirm_destructive");
}

#[test]
fn escape_clears_the_search_until_the_user_picks_another_mode() {
    assert_eq!(read::<LauncherEscape>(None), Ok(EscapeMode::Clear));
    for (mode, word) in EscapeMode::ALL
        .into_iter()
        .zip(["clear", "prefix", "close"])
    {
        let stored = to_stored::<LauncherEscape>(&mode);
        assert_eq!(stored, json!(word));
        assert_eq!(read::<LauncherEscape>(Some(&stored)), Ok(mode));
    }
}

#[test]
fn an_escape_mode_nobody_knows_reads_as_clear_and_is_reported() {
    for bad in [json!("dismiss"), json!("Clear"), json!(1), json!(false)] {
        let (value, wrong) = read::<LauncherEscape>(Some(&bad)).expect_err("a bad mode");
        assert_eq!(value, EscapeMode::Clear);
        assert_eq!(wrong.key, "launcher.escape");
        assert_eq!(wrong.found, bad);
    }
}

#[test]
fn a_console_level_becomes_the_file_level_of_the_same_name() {
    use crate::console::Level;
    let pairs = [
        (Level::Error, FileLevel::Error),
        (Level::Warn, FileLevel::Warn),
        (Level::Info, FileLevel::Info),
        (Level::Debug, FileLevel::Debug),
        (Level::Trace, FileLevel::Trace),
    ];
    for (console, file) in pairs {
        assert_eq!(FileLevel::from(console), file, "{console:?}");
    }
}

#[test]
fn the_levels_map_onto_the_consoles_in_the_same_order_and_off_comes_last() {
    use crate::console::Level;
    let levels: Vec<Level> = FileLevel::ALL.iter().filter_map(|l| l.level()).collect();
    assert_eq!(levels, Level::ALL);
    assert_eq!(FileLevel::ALL.last(), Some(&FileLevel::Off));
}

#[test]
fn the_welcome_counts_as_never_seen_until_it_stored_its_revision() {
    assert_eq!(WelcomeSeenRevision::KEY, "welcome.seen_revision");
    assert_eq!(read::<WelcomeSeenRevision>(None), Ok(None));
    assert_eq!(read::<WelcomeSeenRevision>(Some(&json!(1))), Ok(Some(1)));
}

#[test]
fn a_stored_value_of_the_right_type_is_read() {
    assert_eq!(read::<FrecencyEnabled>(Some(&json!(false))), Ok(false));
    assert_eq!(
        read::<UpdatesAutomaticChecks>(Some(&json!(true))),
        Ok(Some(true))
    );
    assert_eq!(read::<WebsiteMetadataCacheTtlDays>(Some(&json!(7))), Ok(7));
}

#[test]
fn a_value_of_the_wrong_type_reads_as_the_default_and_is_reported() {
    assert_eq!(
        read::<FrecencyEnabled>(Some(&json!("yes"))),
        Err((
            true,
            WrongType {
                key: "frecency.enabled",
                found: json!("yes"),
            }
        ))
    );
}

#[test]
fn an_unset_option_is_stored_as_null() {
    assert_eq!(to_stored::<UpdatesSkippedVersion>(&None), Value::Null);
    assert_eq!(
        to_stored::<UpdatesSkippedVersion>(&Some("0.17.0".to_owned())),
        json!("0.17.0")
    );
}

/// The values `7181e771:src-tauri/src/lib.rs` ensures at start-up, so a profile
/// both builds share stays the same.
#[test]
fn the_start_defaults_are_those_of_the_tauri_build() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens"),
    );
    ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
    assert_eq!(
        store.entries(),
        vec![
            ("control_channel.enabled".to_owned(), json!(false)),
            ("frecency.enabled".to_owned(), json!(true)),
            ("global_shortcut".to_owned(), json!("CmdOrCtrl+Shift+Space")),
            ("mascot_mode".to_owned(), json!("center")),
            ("random_mascots".to_owned(), json!(true)),
            ("show_nsfw_mascots".to_owned(), json!(true)),
            ("website_metadata.cache_ttl_days".to_owned(), json!(30)),
        ]
    );
}

#[test]
fn the_start_defaults_keep_a_value_the_user_set() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens"),
    );
    store.set("mascot_mode", json!("off"));
    ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
    assert_eq!(store.get("mascot_mode"), Some(json!("off")));
}
