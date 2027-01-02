// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Building the collector at process start from the stored console
//! setting, and following the setting afterwards (ADR 87).

use serde_json::{Value, json};

use crate::console::Collector;

use super::SettingsStore;
use super::keys::{DevConsoleEnabled, LogFileLevel, SettingKey as _};
use super::notifier::SettingsNotifier;

/// The settings key of the console's switch on the Developer page of
/// Settings. A boolean, off by default.
pub const SETTING_KEY: &str = "dev_console.enabled";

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
    let mut level_watch = notifier
        .watch_with_initial::<LogFileLevel>(store.get(LogFileLevel::KEY).unwrap_or(Value::Null));
    collector.set_file_level(level_watch.get().level());

    let mut watch = notifier.watch_with_initial::<DevConsoleEnabled>(json!(stored));
    let followed = collector.clone();
    crate::runtime::spawn(async move {
        while let Some(enabled) = watch.changed().await {
            followed.set_enabled(enabled);
        }
    });
    let level_followed = collector.clone();
    crate::runtime::spawn(async move {
        while let Some(level) = level_watch.changed().await {
            level_followed.set_file_level(level.level());
        }
    });
    collector.spawn_watchdog();
    collector
}

#[cfg(test)]
#[path = "console_start_tests.rs"]
mod tests;
