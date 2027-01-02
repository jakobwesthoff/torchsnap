// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Building the collector at process start from the stored console
//! setting, and following the setting afterwards (ADR 0037).

use serde_json::json;

use crate::console::{Collector, Level};

use super::SettingsStore;
use super::keys::{self, LogFileLevel, SettingKey as _};
use super::notifier::SettingsNotifier;

/// The settings key of the switch in the Advanced group of the General
/// page. A boolean, off by default.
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

/// The level a stored value names, `None` for off. A value that is no
/// level reads as the default, and the first read of it is reported.
fn file_level(stored: Option<&serde_json::Value>) -> Option<Level> {
    match keys::read::<LogFileLevel>(stored) {
        Ok(level) => level.level(),
        Err((level, wrong)) => {
            log::warn!(
                setting:% = wrong.key, found:% = wrong.found, used = level.label();
                "Used {2} for the setting {0}: it holds {1}, which is no log level",
                wrong.key,
                wrong.found,
                level.label()
            );
            level.level()
        }
    }
}

#[cfg(test)]
#[path = "console_start_tests.rs"]
mod tests;
