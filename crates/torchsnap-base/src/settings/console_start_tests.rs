// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use super::*;
use crate::console::Level;
use crate::settings::{Durability, FileSettingsStore};

fn store_with(value: Option<bool>) -> (tempfile::TempDir, FileSettingsStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
        .expect("opens");
    if let Some(value) = value {
        store.set(SETTING_KEY, json!(value));
    }
    (dir, store)
}

/// The first logging step after settings load.
fn first_step(collector: &Collector) {
    collector.log().write(
        Level::Error,
        "app.start",
        "first step after settings load",
        vec![],
        None,
    );
}

#[test]
fn with_the_setting_on_the_first_logging_step_after_settings_load_is_in_the_buffer() {
    let (_dir, store) = store_with(Some(true));
    let collector = start(&store, &SettingsNotifier::new());
    first_step(&collector);
    let held = collector.records();
    assert!(
        held.iter()
            .any(|r| r.message == "first step after settings load"),
        "{held:#?}"
    );
}

#[test]
fn with_the_setting_off_or_unset_nothing_is_collected() {
    for stored in [Some(false), None] {
        let (_dir, store) = store_with(stored);
        let collector = start(&store, &SettingsNotifier::new());
        first_step(&collector);
        assert_eq!(collector.len(), 0, "{stored:?}");
        assert!(!collector.holds_buffer());
    }
}

use crate::console::Level as ConsoleLevel;

#[test]
fn the_stored_log_file_level_is_the_collectors_and_warn_without_one() {
    let (_dir, store) = store_with(None);
    let collector = start(&store, &SettingsNotifier::new());
    assert_eq!(collector.file_level(), Some(ConsoleLevel::Warn));

    store.set("log_file.level", json!("trace"));
    let collector = start(&store, &SettingsNotifier::new());
    assert_eq!(collector.file_level(), Some(ConsoleLevel::Trace));
}

#[test]
fn a_stored_log_file_level_nobody_knows_starts_as_warn() {
    let (_dir, store) = store_with(None);
    store.set("log_file.level", json!("verbose"));

    let collector = start(&store, &SettingsNotifier::new());

    assert_eq!(collector.file_level(), Some(ConsoleLevel::Warn));
}

async fn until_level(collector: &Collector, level: Option<ConsoleLevel>) {
    // Ten seconds: a loaded machine can keep the follower waiting longer
    // than the two seconds the other waits in this file take.
    for _ in 0..1000 {
        if collector.file_level() == level {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "the file level never became {level:?}, it is {:?}",
        collector.file_level()
    );
}

#[tokio::test]
async fn the_log_file_level_follows_its_setting_and_survives_a_bad_value() {
    let (_dir, store) = store_with(None);
    let notifier = SettingsNotifier::new();
    let collector = start(&store, &notifier);

    notifier.notify("log_file.level", json!("debug"));
    until_level(&collector, Some(ConsoleLevel::Debug)).await;
    notifier.notify("log_file.level", json!("verbose"));
    until_level(&collector, Some(ConsoleLevel::Warn)).await;
    notifier.notify("log_file.level", json!("info"));
    until_level(&collector, Some(ConsoleLevel::Info)).await;
    notifier.notify("log_file.level", serde_json::Value::Null);
    until_level(&collector, Some(ConsoleLevel::Warn)).await;
    notifier.notify("log_file.level", json!("error"));
    until_level(&collector, Some(ConsoleLevel::Error)).await;
}

#[test]
fn a_stored_off_starts_the_collector_without_a_file_level() {
    let (_dir, store) = store_with(None);
    store.set("log_file.level", json!("off"));

    let collector = start(&store, &SettingsNotifier::new());

    assert_eq!(collector.file_level(), None);
}

#[tokio::test]
async fn the_log_file_goes_off_and_comes_back_with_its_setting() {
    let (_dir, store) = store_with(None);
    let notifier = SettingsNotifier::new();
    let collector = start(&store, &notifier);

    notifier.notify("log_file.level", json!("off"));
    until_level(&collector, None).await;
    notifier.notify("log_file.level", json!("info"));
    until_level(&collector, Some(ConsoleLevel::Info)).await;
}

async fn until(collector: &Collector, enabled: bool) {
    for _ in 0..200 {
        if collector.is_enabled() == enabled {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("collector never became enabled={enabled}");
}

#[tokio::test]
async fn a_change_of_the_setting_turns_collection_on_and_off() {
    let (_dir, store) = store_with(Some(false));
    let notifier = SettingsNotifier::new();
    let collector = start(&store, &notifier);

    notifier.notify(SETTING_KEY, json!(true));
    until(&collector, true).await;
    first_step(&collector);
    assert!(collector.records().iter().any(|r| r.target == "app.start"));

    notifier.notify(SETTING_KEY, json!(false));
    until(&collector, false).await;
    assert!(!collector.holds_buffer());
}
