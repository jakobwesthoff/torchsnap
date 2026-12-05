// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Removing a gadget's settings when its uninstall completes.

use anyhow::Context;

use crate::settings::store::SettingsStore;

/// Remove every setting the host writes for a gadget and persist the
/// result.
///
/// The host writes exactly two shapes of key per gadget: `enabled.<id>`
/// and `gadgets.<id>.*`. Matching the exact key plus the prefix with
/// its trailing dot keeps gadgets whose ids share a text prefix
/// (`calc` and `calculator`) apart.
pub fn strip_gadget_settings(settings: &dyn SettingsStore, gadget_id: &str) -> anyhow::Result<()> {
    let enabled_key = format!("enabled.{gadget_id}");
    let prefix = format!("gadgets.{gadget_id}.");
    for key in settings.keys() {
        if key == enabled_key || key.starts_with(&prefix) {
            settings.delete(&key);
        }
    }
    settings
        .save()
        .context("persist settings after removing the gadget's keys")
}

// =========================================================
// In-memory test double
// =========================================================

#[cfg(test)]
pub use memory::MemorySettings;

#[cfg(test)]
mod memory {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::{Value, json};
    use tokio::sync::broadcast;

    use crate::settings::store::{SettingChange, SettingsStore, SettingsStoreError};

    /// Settings store that keeps its keys in memory, counts saves, and
    /// can be told to fail on save.
    pub struct MemorySettings {
        entries: Mutex<BTreeMap<String, Value>>,
        saves: AtomicUsize,
        fail_save: bool,
        notified: Mutex<Vec<String>>,
        changes: broadcast::Sender<SettingChange>,
    }

    impl MemorySettings {
        pub fn with_keys(keys: &[&str]) -> Self {
            Self {
                entries: Mutex::new(keys.iter().map(|k| (k.to_string(), json!(true))).collect()),
                saves: AtomicUsize::new(0),
                fail_save: false,
                notified: Mutex::new(Vec::new()),
                changes: broadcast::channel(4).0,
            }
        }

        #[must_use]
        pub fn failing_save(mut self) -> Self {
            self.fail_save = true;
            self
        }

        pub fn save_count(&self) -> usize {
            self.saves.load(Ordering::SeqCst)
        }

        /// The keys announced with `notify`, in order.
        pub fn notified(&self) -> Vec<String> {
            self.notified
                .lock()
                .expect("test settings lock is never poisoned")
                .clone()
        }
    }

    impl SettingsStore for MemorySettings {
        fn get(&self, key: &str) -> Option<Value> {
            self.entries
                .lock()
                .expect("test settings lock is never poisoned")
                .get(key)
                .cloned()
        }

        fn set(&self, key: &str, value: Value) {
            self.entries
                .lock()
                .expect("test settings lock is never poisoned")
                .insert(key.to_string(), value);
        }

        fn delete(&self, key: &str) -> bool {
            self.entries
                .lock()
                .expect("test settings lock is never poisoned")
                .remove(key)
                .is_some()
        }

        fn keys(&self) -> Vec<String> {
            self.entries
                .lock()
                .expect("test settings lock is never poisoned")
                .keys()
                .cloned()
                .collect()
        }

        fn entries(&self) -> Vec<(String, Value)> {
            self.entries
                .lock()
                .expect("test settings lock is never poisoned")
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        }

        fn save(&self) -> Result<(), SettingsStoreError> {
            self.saves.fetch_add(1, Ordering::SeqCst);
            if self.fail_save {
                return Err(SettingsStoreError::Save {
                    path: PathBuf::from("settings.json"),
                    source: "disk full".into(),
                });
            }
            Ok(())
        }

        fn notify(&self, key: &str) {
            self.notified
                .lock()
                .expect("test settings lock is never poisoned")
                .push(key.to_string());
        }

        fn subscribe(&self) -> broadcast::Receiver<SettingChange> {
            self.changes.subscribe()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_the_enabled_key_and_the_gadget_prefix() {
        let settings = MemorySettings::with_keys(&[
            "enabled.foo",
            "enabled.foobar",
            "gadgets.foo.alpha",
            "gadgets.foo.nested.key",
            "appearance.theme",
        ]);

        strip_gadget_settings(&settings, "foo").expect("strip should succeed");

        assert_eq!(settings.keys(), vec!["appearance.theme", "enabled.foobar"]);
        assert_eq!(settings.save_count(), 1);
    }

    /// A gadget id that is a text prefix of another id must not take
    /// the longer id's settings with it.
    #[test]
    fn keeps_the_keys_of_gadgets_whose_id_extends_the_stripped_one() {
        let settings = MemorySettings::with_keys(&[
            "enabled.calc",
            "enabled.calculator",
            "gadgets.calc.shortcut",
            "gadgets.calculator.history",
        ]);

        strip_gadget_settings(&settings, "calc").expect("strip should succeed");

        assert_eq!(
            settings.keys(),
            vec!["enabled.calculator", "gadgets.calculator.history"]
        );
    }

    #[test]
    fn saves_even_when_nothing_matched() {
        let settings = MemorySettings::with_keys(&["appearance.theme"]);

        strip_gadget_settings(&settings, "foo").expect("strip should succeed");

        assert_eq!(settings.keys(), vec!["appearance.theme"]);
        assert_eq!(settings.save_count(), 1);
    }

    #[test]
    fn propagates_a_failed_save() {
        let settings = MemorySettings::with_keys(&["enabled.foo"]).failing_save();

        let error = strip_gadget_settings(&settings, "foo").expect_err("save failure must surface");

        assert!(format!("{error:#}").contains("disk full"));
    }
}
