// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Building the collector at process start from the stored console
//! setting, and following the setting afterwards (ADR 0084).

use serde_json::json;

use crate::settings::SettingsStore;
use crate::settings::keys::{self, LogFileLevel, SettingKey as _};
use crate::settings::notifier::SettingsNotifier;

use super::Collector;

/// The settings key of the switch in the Advanced group of the General
/// page. A boolean, off by default.
pub const SETTING_KEY: &str = "devConsole.enabled";

/// Build the collector from the stored value of [`SETTING_KEY`] and
/// keep it in step with the setting.
///
/// Call this before anything that can log, so that a start with the
/// setting on holds the records of the start itself, a failed settings
/// load excepted. Nothing is collected while the setting is off, and a
/// switch to on starts collecting from that moment.
pub fn start(store: &dyn SettingsStore, notifier: &SettingsNotifier) -> Collector {
    let stored = store
        .get(SETTING_KEY)
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let collector = Collector::new(stored);
    let stored_level = store.get(LogFileLevel::KEY);
    collector.set_file_level(file_level(stored_level.as_ref()));

    let mut watch = notifier.watch_with_initial::<bool>(SETTING_KEY, json!(stored));
    let followed = collector.clone();
    crate::runtime::spawn(async move {
        while let Some(enabled) = watch.changed().await {
            followed.set_enabled(enabled);
        }
    });
    // The level is watched as plain JSON: a typed watch panics on a value
    // it cannot read, which would end this task for the rest of the run.
    let mut level_watch = notifier.watch_with_initial::<serde_json::Value>(
        LogFileLevel::KEY,
        stored_level.unwrap_or(serde_json::Value::Null),
    );
    let level_followed = collector.clone();
    crate::runtime::spawn(async move {
        while let Some(value) = level_watch.changed().await {
            level_followed.set_file_level(file_level(Some(&value)));
        }
    });
    collector.spawn_watchdog();
    collector
}

/// The level a stored value names. A value that is no level reads as the
/// default, and the first read of it is reported.
fn file_level(stored: Option<&serde_json::Value>) -> super::Level {
    match keys::read::<LogFileLevel>(stored) {
        Ok(level) => level.into(),
        Err((level, wrong)) => {
            log::warn!(
                "the setting {} holds {}, which is no log level: using {}",
                wrong.key,
                wrong.found,
                level.label()
            );
            level.into()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::console::Level;
    use crate::settings::FileSettingsStore;

    fn store_with(value: Option<bool>) -> (tempfile::TempDir, FileSettingsStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FileSettingsStore::open(dir.path().join("settings.json")).expect("opens");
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

    use crate::console::Level as FileLevel;

    #[test]
    fn the_stored_log_file_level_is_the_collectors_and_warn_without_one() {
        let (_dir, store) = store_with(None);
        let collector = start(&store, &SettingsNotifier::new());
        assert_eq!(collector.file_level(), FileLevel::Warn);

        store.set("logFile.level", json!("trace"));
        let collector = start(&store, &SettingsNotifier::new());
        assert_eq!(collector.file_level(), FileLevel::Trace);
    }

    #[test]
    fn a_stored_log_file_level_nobody_knows_starts_as_warn() {
        let (_dir, store) = store_with(None);
        store.set("logFile.level", json!("verbose"));

        let collector = start(&store, &SettingsNotifier::new());

        assert_eq!(collector.file_level(), FileLevel::Warn);
    }

    async fn until_level(collector: &Collector, level: FileLevel) {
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

        notifier.notify("logFile.level", json!("debug"));
        until_level(&collector, FileLevel::Debug).await;
        notifier.notify("logFile.level", json!("verbose"));
        until_level(&collector, FileLevel::Warn).await;
        notifier.notify("logFile.level", json!("info"));
        until_level(&collector, FileLevel::Info).await;
        notifier.notify("logFile.level", serde_json::Value::Null);
        until_level(&collector, FileLevel::Warn).await;
        notifier.notify("logFile.level", json!("error"));
        until_level(&collector, FileLevel::Error).await;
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
}
