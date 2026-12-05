// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SettingsPort` over core's `SettingsStore` (`settings.json`).

use std::sync::{Arc, Mutex};

use futures::StreamExt as _;
use futures::stream::BoxStream;
use serde_json::Value;
use torchsnap_core::error::SharedError;
use torchsnap_core::settings::{SettingChange, SettingsStore};

use crate::bridge::pump::{self, Broadcast};
use crate::ports::PortError;
use crate::ports::settings::SettingsPort;

pub struct CoreSettings {
    store: Arc<dyn SettingsStore>,
    /// Held for a whole write, so one write's set, save and notify stay
    /// together: the quit path writes from the main thread while a drain
    /// may still run on the blocking pool. The store serialises the saves
    /// themselves.
    writing: Mutex<()>,
}

impl CoreSettings {
    pub fn new(store: Arc<dyn SettingsStore>) -> Self {
        Self {
            store,
            writing: Mutex::new(()),
        }
    }
}

impl SettingsPort for CoreSettings {
    fn entries(&self) -> Vec<(String, Value)> {
        self.store.entries()
    }

    fn write(&self, changes: Vec<(String, Value)>) -> Result<(), PortError> {
        // A writer that panicked left nothing half-done that the next
        // write depends on: each write sets its keys again from scratch.
        let _writing = self
            .writing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for (key, value) in &changes {
            if value.is_null() {
                self.store.delete(key);
            } else {
                self.store.set(key, value.clone());
            }
        }
        let saved = self.store.save();
        for (key, _) in &changes {
            self.store.notify(key);
        }
        saved.map_err(|error| {
            PortError::caused_by("Could not save the settings", SharedError::new(error))
        })
    }

    fn changes(&self) -> BoxStream<'static, Broadcast<SettingChange>> {
        pump::broadcast_stream(self.store.subscribe()).boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt as _;
    use futures::executor::block_on;
    use serde_json::json;
    use torchsnap_core::error::find_source;
    use torchsnap_core::settings::FileSettingsStore;

    use super::*;

    fn port_in(dir: &tempfile::TempDir) -> (Arc<dyn SettingsStore>, CoreSettings) {
        let store: Arc<dyn SettingsStore> =
            Arc::new(FileSettingsStore::open(dir.path().join("settings.json")).expect("opens"));
        (store.clone(), CoreSettings::new(store))
    }

    #[test]
    fn a_write_sets_saves_and_announces_each_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, port) = port_in(&dir);
        store.set("updates.skippedVersion", json!("0.17.0"));
        let mut changes = port.changes();

        port.write(vec![
            ("mascotMode".to_owned(), json!("off")),
            ("updates.skippedVersion".to_owned(), Value::Null),
        ])
        .expect("saves");

        let on_disk: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("settings.json")).expect("saved"),
        )
        .expect("JSON");
        assert_eq!(on_disk, json!({"mascotMode": "off"}));
        assert_eq!(
            block_on(changes.next()),
            Some(Broadcast::Item(SettingChange {
                key: "mascotMode".to_owned(),
                value: json!("off"),
            }))
        );
        assert_eq!(
            block_on(changes.next()),
            Some(Broadcast::Item(SettingChange {
                key: "updates.skippedVersion".to_owned(),
                value: Value::Null,
            }))
        );
    }

    /// The update machine saves on the raw store while the port writes the
    /// user's changes: set, save and notify, without the port's lock.
    #[test]
    fn a_write_racing_a_save_on_the_raw_store_both_succeed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, port) = port_in(&dir);
        let port = Arc::new(port);

        let writers: Vec<_> = (0..4)
            .map(|thread| {
                let port = port.clone();
                std::thread::spawn(move || {
                    for round in 0..100 {
                        let value = json!("x".repeat(1 + (thread + round) % 3 * 2000));
                        port.write(vec![("mascotMode".to_owned(), value)])
                            .expect("the write saves");
                    }
                })
            })
            .collect();
        let updater = {
            let store = store.clone();
            std::thread::spawn(move || {
                for round in 0..400 {
                    store.set("updates.lastCheck", json!(round));
                    store.save().expect("the update machine's save succeeds");
                    store.notify("updates.lastCheck");
                }
            })
        };
        for writer in writers {
            writer.join().expect("no write panics");
        }
        updater.join().expect("no save panics");

        let on_disk: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
        )
        .expect("the file is valid JSON");
        assert!(on_disk["mascotMode"].is_string());
        assert!(on_disk["updates.lastCheck"].is_number());
    }

    #[test]
    fn an_empty_write_saves_the_store_and_announces_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, port) = port_in(&dir);
        store.set("mascotMode", json!("off"));
        let mut changes = port.changes();

        port.write(Vec::new()).expect("saves");

        let on_disk: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("settings.json")).expect("saved"),
        )
        .expect("JSON");
        assert_eq!(on_disk, json!({"mascotMode": "off"}));
        assert!(
            changes.next().now_or_never().is_none(),
            "no key was written, so none is announced"
        );
    }

    #[test]
    fn an_empty_write_reports_a_failed_save() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (_store, port) = port_in(&dir);
        std::fs::create_dir(dir.path().join("settings.json")).expect("mkdir");

        let error = port.write(Vec::new()).expect_err("the save fails");

        assert_eq!(error.message, "Could not save the settings");
    }

    #[test]
    fn a_failed_save_still_announces_and_reports_the_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, port) = port_in(&dir);
        // A directory where the file belongs makes the save fail.
        std::fs::create_dir(dir.path().join("settings.json")).expect("mkdir");
        let mut changes = port.changes();

        let error = port
            .write(vec![("frecency.enabled".to_owned(), json!(false))])
            .expect_err("the save fails");

        assert_eq!(error.message, "Could not save the settings");
        let detail = error.detail().expect("the cause is shown");
        assert_eq!(
            error.to_string(),
            format!("Could not save the settings: {detail}")
        );
        assert!(
            error
                .to_string()
                .starts_with("Could not save the settings: save the settings to "),
            "{error}"
        );
        assert!(
            detail.starts_with(&format!(
                "save the settings to {}: move the temporary file into place at ",
                dir.path().join("settings.json").display()
            )),
            "{detail}"
        );
        let cause = error.cause.as_ref().expect("the store error is kept");
        let io = find_source::<std::io::Error>(&***cause).expect("the io error below it is kept");
        assert_eq!(io.kind(), std::io::ErrorKind::IsADirectory);
        assert_eq!(store.get("frecency.enabled"), Some(json!(false)));
        assert!(matches!(block_on(changes.next()), Some(Broadcast::Item(_))));
    }
}
