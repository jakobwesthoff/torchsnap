// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings store
//
// The key-value store behind `settings.json`. `FileSettingsStore` reads
// and writes one flat JSON object whose keys are dotted names
// (`controlChannel.enabled`, `gadgets.<id>.<key>`). The Tauri app
// wrote the same shape, so its profile carries over.
// =========================================================

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::Context;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::error::Cause;

/// How many unread changes a subscriber may fall behind before it
/// loses the oldest ones.
const CHANGE_CAPACITY: usize = 256;

/// A setting that changed, as announced to subscribers.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingChange {
    pub key: String,
    /// The new value; `Value::Null` when the key is gone.
    pub value: Value,
}

/// Why the settings could not be written to disk.
#[derive(Debug, thiserror::Error)]
pub enum SettingsStoreError {
    #[error("save the settings to {}", path.display())]
    Save {
        path: PathBuf,
        #[source]
        source: Cause,
    },
}

/// The settings every host component reads and writes.
pub trait SettingsStore: Send + Sync + 'static {
    fn get(&self, key: &str) -> Option<Value>;

    /// Change the value in memory. Nobody is told: a change reaches
    /// subscribers only through `notify`. That keeps start-up writes
    /// of default values quiet.
    fn set(&self, key: &str, value: Value);

    /// Remove `key`. False when it was not set.
    fn delete(&self, key: &str) -> bool;

    fn keys(&self) -> Vec<String>;

    fn entries(&self) -> Vec<(String, Value)>;

    /// Write the store to disk.
    fn save(&self) -> Result<(), SettingsStoreError>;

    /// Send the current value of `key` to every subscriber.
    fn notify(&self, key: &str);

    /// Receive the changes announced from now on.
    fn subscribe(&self) -> broadcast::Receiver<SettingChange>;
}

// =========================================================
// FileSettingsStore
// =========================================================

/// A `settings.json` file held in memory.
pub struct FileSettingsStore {
    path: PathBuf,
    // Sorted, so a saved file is stable between runs.
    entries: Mutex<BTreeMap<String, Value>>,
    changes: broadcast::Sender<SettingChange>,
}

impl FileSettingsStore {
    /// Load the file at `path`. A missing file is an empty store. A
    /// file that is not a flat JSON object is an error: the next
    /// `save` would overwrite it, and that is not done silently.
    pub fn open(path: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let path = path.into();
        let entries = read_entries(&path)?;
        let (changes, _) = broadcast::channel(CHANGE_CAPACITY);
        Ok(Self {
            path,
            entries: Mutex::new(entries),
            changes,
        })
    }

    /// Read the file again, for edits made behind this store's back.
    /// Announces every key whose value differs afterwards and returns
    /// those keys.
    pub fn reload(&self) -> anyhow::Result<Vec<String>> {
        let fresh = read_entries(&self.path)?;
        let mut changed = Vec::new();
        {
            let mut entries = self.entries.lock().expect("entries lock not poisoned");
            for key in entries.keys().chain(fresh.keys()) {
                if entries.get(key) != fresh.get(key) && !changed.contains(key) {
                    changed.push(key.clone());
                }
            }
            *entries = fresh;
        }
        for key in &changed {
            self.notify(key);
        }
        Ok(changed)
    }

    fn write_file(&self) -> anyhow::Result<()> {
        let bytes = {
            let entries = self.entries.lock().expect("entries lock not poisoned");
            serde_json::to_vec_pretty(&*entries).context("serialize the settings")?
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        let staging = self.path.with_extension("json.tmp");
        std::fs::write(&staging, bytes).with_context(|| format!("write {}", staging.display()))?;
        std::fs::rename(&staging, &self.path)
            .with_context(|| format!("move {} into place", self.path.display()))
    }
}

/// The entries of the file at `path`; none when it does not exist.
fn read_entries(path: &std::path::Path) -> anyhow::Result<BTreeMap<String, Value>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .with_context(|| format!("parse {} as a flat JSON object", path.display()))
}

impl SettingsStore for FileSettingsStore {
    fn get(&self, key: &str) -> Option<Value> {
        self.entries
            .lock()
            .expect("entries lock not poisoned")
            .get(key)
            .cloned()
    }

    fn set(&self, key: &str, value: Value) {
        self.entries
            .lock()
            .expect("entries lock not poisoned")
            .insert(key.to_string(), value);
    }

    fn delete(&self, key: &str) -> bool {
        self.entries
            .lock()
            .expect("entries lock not poisoned")
            .remove(key)
            .is_some()
    }

    fn keys(&self) -> Vec<String> {
        self.entries
            .lock()
            .expect("entries lock not poisoned")
            .keys()
            .cloned()
            .collect()
    }

    fn entries(&self) -> Vec<(String, Value)> {
        self.entries
            .lock()
            .expect("entries lock not poisoned")
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    /// Writes to a sibling file and renames it over the target, so a
    /// reader (the other build, `jq`) never sees half a file.
    fn save(&self) -> Result<(), SettingsStoreError> {
        self.write_file().map_err(|error| SettingsStoreError::Save {
            path: self.path.clone(),
            source: error.into(),
        })
    }

    fn notify(&self, key: &str) {
        let value = self.get(key).unwrap_or(Value::Null);
        // No subscriber is not an error.
        crate::best_effort::discard(
            self.changes.send(SettingChange {
                key: key.to_string(),
                value,
            }),
            "the receiver may be gone",
        );
    }

    fn subscribe(&self) -> broadcast::Receiver<SettingChange> {
        self.changes.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn store_in(dir: &tempfile::TempDir) -> FileSettingsStore {
        FileSettingsStore::open(dir.path().join("settings.json")).expect("opens")
    }

    #[test]
    fn a_missing_file_is_an_empty_store() {
        let dir = tempfile::tempdir().expect("tempdir");

        let store = store_in(&dir);

        assert!(store.keys().is_empty());
        assert_eq!(store.get("globalShortcut"), None);
    }

    /// The shape the Tauri store plugin writes and `tools/bench-memory`
    /// edits with `jq`: a flat object with dotted keys.
    #[test]
    fn reads_the_flat_dotted_key_file_the_tauri_store_writes() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{
              "controlChannel.enabled": true,
              "gadgets.clipboard-manager.retentionDays": 30,
              "globalShortcut": "CmdOrCtrl+Shift+Space"
            }"#,
        )
        .expect("write fixture");

        let store = store_in(&dir);

        assert_eq!(store.get("controlChannel.enabled"), Some(json!(true)));
        assert_eq!(
            store.get("gadgets.clipboard-manager.retentionDays"),
            Some(json!(30))
        );
        assert_eq!(
            store.get("globalShortcut"),
            Some(json!("CmdOrCtrl+Shift+Space"))
        );
    }

    #[test]
    fn save_writes_a_flat_object_that_opens_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        store.set("frecency.enabled", json!(false));
        store.set("enabled.calculator", json!(true));

        store.save().expect("saves");

        let written: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
        )
        .expect("valid JSON");
        assert_eq!(
            written,
            json!({"frecency.enabled": false, "enabled.calculator": true})
        );
        let reopened = store_in(&dir);
        assert_eq!(reopened.get("frecency.enabled"), Some(json!(false)));
        assert!(!dir.path().join("settings.json.tmp").exists());
    }

    #[test]
    fn a_failed_save_names_the_file_and_keeps_the_io_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let store = FileSettingsStore::open(&path).expect("opens");
        // A directory where the save stages its file makes the write fail.
        std::fs::create_dir(dir.path().join("settings.json.tmp")).expect("mkdir");

        let error = store.save().expect_err("the staging file is a directory");

        let SettingsStoreError::Save { path: failed, .. } = &error;
        assert_eq!(failed, &path);
        assert!(
            crate::error::find_source::<std::io::Error>(&error).is_some(),
            "{}",
            crate::error::Chain(&error)
        );
        let text = crate::error::Chain(&error).to_string();
        assert!(
            text.starts_with(&format!("save the settings to {}: write ", path.display())),
            "{text}"
        );
    }

    #[test]
    fn save_creates_a_missing_parent_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("app.torchsnap").join("settings.json");
        let store = FileSettingsStore::open(&path).expect("opens");

        store.save().expect("saves");

        assert!(path.exists());
    }

    #[test]
    fn a_file_that_is_not_a_flat_object_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        for content in ["", "[1, 2]", "not json", "\"text\""] {
            std::fs::write(&path, content).expect("write fixture");

            assert!(FileSettingsStore::open(&path).is_err(), "{content:?}");
        }
        assert_eq!(
            std::fs::read_to_string(&path).expect("file kept"),
            "\"text\""
        );
    }

    #[test]
    fn delete_reports_whether_the_key_existed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        store.set("mascotMode", json!("center"));

        assert!(store.delete("mascotMode"));
        assert!(!store.delete("mascotMode"));
        assert_eq!(store.get("mascotMode"), None);
    }

    #[test]
    fn entries_and_keys_list_what_is_set() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        store.set("b", json!(2));
        store.set("a", json!(1));

        assert_eq!(store.keys(), vec!["a", "b"]);
        assert_eq!(
            store.entries(),
            vec![("a".to_string(), json!(1)), ("b".to_string(), json!(2))]
        );
    }

    #[test]
    fn set_stays_quiet_and_notify_announces_the_current_value() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let mut changes = store.subscribe();

        store.set("randomMascots", json!(false));
        assert!(changes.try_recv().is_err());

        store.notify("randomMascots");
        assert_eq!(
            changes.try_recv().expect("announced"),
            SettingChange {
                key: "randomMascots".to_string(),
                value: json!(false),
            }
        );
    }

    #[test]
    fn notify_of_an_unset_key_announces_null() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        let mut changes = store.subscribe();

        store.notify("gone");

        assert_eq!(changes.try_recv().expect("announced").value, Value::Null);
    }

    #[test]
    fn notify_without_subscribers_does_not_fail() {
        let dir = tempfile::tempdir().expect("tempdir");

        store_in(&dir).notify("anything");
    }

    #[test]
    fn reload_announces_changed_added_and_removed_keys() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"kept": 1, "changed": 1, "removed": 1}"#).expect("write");
        let store = store_in(&dir);
        let mut changes = store.subscribe();
        std::fs::write(&path, r#"{"kept": 1, "changed": 2, "added": 1}"#).expect("write");

        let mut reloaded = store.reload().expect("reloads");
        reloaded.sort();

        assert_eq!(reloaded, vec!["added", "changed", "removed"]);
        assert_eq!(store.get("changed"), Some(json!(2)));
        assert_eq!(store.get("removed"), None);
        let mut announced = Vec::new();
        while let Ok(change) = changes.try_recv() {
            announced.push((change.key, change.value));
        }
        announced.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            announced,
            vec![
                ("added".to_string(), json!(1)),
                ("changed".to_string(), json!(2)),
                ("removed".to_string(), Value::Null),
            ]
        );
    }

    #[test]
    fn reload_of_an_unchanged_file_announces_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        store.set("a", json!(1));
        store.save().expect("saves");

        assert!(store.reload().expect("reloads").is_empty());
    }

    #[test]
    fn a_broken_file_keeps_the_entries_on_reload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_in(&dir);
        store.set("a", json!(1));
        std::fs::write(dir.path().join("settings.json"), "{ broken").expect("write");

        assert!(store.reload().is_err());
        assert_eq!(store.get("a"), Some(json!(1)));
    }
}
