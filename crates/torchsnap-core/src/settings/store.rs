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
use std::io::Write as _;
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
    /// Held for a whole save. Several components save through one store
    /// (the settings drain, the update machine, gadget installs), and each
    /// save replaces the file with a snapshot, so the later snapshot has
    /// to be the later write.
    saving: Mutex<()>,
}

impl FileSettingsStore {
    /// Load the file at `path`. A missing file is an empty store. A
    /// file that is not a flat JSON object is an error: the next
    /// `save` would overwrite it, and that is not done silently.
    pub fn open(path: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let path = path.into();
        let entries = read_entries(&path).map_err(EntriesError::into_error)?;
        Ok(Self::with_entries(path, entries))
    }

    /// [`FileSettingsStore::open`] for a start that must not depend on
    /// the file being intact. A file that does not parse is moved to
    /// `settings.json.broken-<date>-<time>` next to it and the store starts
    /// empty, so the damaged file is neither lost nor overwritten. A file
    /// that cannot be read at all is still an error: it is not known to be
    /// damaged, and moving it would hide a permission problem.
    pub fn open_or_recover(path: impl Into<PathBuf>) -> anyhow::Result<(Self, Option<Recovered>)> {
        recover_at(&path.into(), chrono::Local::now())
    }

    fn with_entries(path: PathBuf, entries: BTreeMap<String, Value>) -> Self {
        let (changes, _) = broadcast::channel(CHANGE_CAPACITY);
        Self {
            path,
            entries: Mutex::new(entries),
            changes,
            saving: Mutex::new(()),
        }
    }

    /// Read the file again, for edits made behind this store's back.
    /// Announces every key whose value differs afterwards and returns
    /// those keys.
    pub fn reload(&self) -> anyhow::Result<Vec<String>> {
        let fresh = read_entries(&self.path).map_err(EntriesError::into_error)?;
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
        // A save that panicked left only a temporary file behind, which
        // its drop removed, so the next save starts clean.
        let _saving = self
            .saving
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bytes = {
            let entries = self.entries.lock().expect("entries lock not poisoned");
            serde_json::to_vec_pretty(&*entries).context("serialize the settings")?
        };
        // A bare file name has the empty path as its parent.
        let dir = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        // The temporary file lives next to the target: a rename stays on
        // one volume, and its unique name cannot collide with another
        // process saving the same directory.
        let mut staging = tempfile::NamedTempFile::new_in(dir)
            .with_context(|| format!("create a temporary file in {}", dir.display()))?;
        staging
            .write_all(&bytes)
            .with_context(|| format!("write {}", staging.path().display()))?;
        staging
            .as_file()
            .sync_all()
            .with_context(|| format!("sync {}", staging.path().display()))?;
        staging
            .persist(&self.path)
            .map_err(|error| error.error)
            .with_context(|| {
                format!(
                    "move the temporary file into place at {}",
                    self.path.display()
                )
            })?;
        Ok(())
    }
}

/// Why the file's entries could not be had.
enum EntriesError {
    /// The file exists and could not be read.
    Unreadable(anyhow::Error),
    /// The file was read and is not a flat JSON object.
    Unparsable(anyhow::Error),
}

impl EntriesError {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::Unreadable(error) | Self::Unparsable(error) => error,
        }
    }
}

/// The entries of the file at `path`; none when it does not exist.
fn read_entries(path: &std::path::Path) -> Result<BTreeMap<String, Value>, EntriesError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => {
            return Err(EntriesError::Unreadable(
                anyhow::Error::new(e).context(format!("read {}", path.display())),
            ));
        }
    };
    serde_json::from_slice(&bytes).map_err(|e| {
        EntriesError::Unparsable(
            anyhow::Error::new(e)
                .context(format!("parse {} as a flat JSON object", path.display())),
        )
    })
}

/// What [`FileSettingsStore::open_or_recover`] did about a damaged file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovered {
    /// Where the damaged file is now.
    pub moved_to: PathBuf,
    /// Why it did not parse, the whole chain on one line.
    pub error: String,
}

/// [`FileSettingsStore::open_or_recover`] at a given time, which names the
/// moved file.
fn recover_at(
    path: &std::path::Path,
    now: chrono::DateTime<chrono::Local>,
) -> anyhow::Result<(FileSettingsStore, Option<Recovered>)> {
    match read_entries(path) {
        Ok(entries) => Ok((
            FileSettingsStore::with_entries(path.to_path_buf(), entries),
            None,
        )),
        Err(EntriesError::Unreadable(error)) => Err(error),
        Err(EntriesError::Unparsable(error)) => {
            let moved_to = free_broken_name(path, now);
            std::fs::rename(path, &moved_to).with_context(|| {
                format!(
                    "move the damaged {} to {}",
                    path.display(),
                    moved_to.display()
                )
            })?;
            let recovered = Recovered {
                moved_to,
                error: format!("{error:#}"),
            };
            let store = FileSettingsStore::with_entries(path.to_path_buf(), BTreeMap::new());
            Ok((store, Some(recovered)))
        }
    }
}

/// `<file name>.broken-<YYYYMMDD-HHMMSS>` beside `path`, with `-1`, `-2`
/// appended while that name is taken.
fn free_broken_name(path: &std::path::Path, now: chrono::DateTime<chrono::Local>) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "settings.json".into(), |name| name.to_string_lossy());
    let stamp = now.format("%Y%m%d-%H%M%S");
    let first = path.with_file_name(format!("{name}.broken-{stamp}"));
    if !first.exists() {
        return first;
    }
    (1..)
        .map(|n| path.with_file_name(format!("{name}.broken-{stamp}-{n}")))
        .find(|candidate| !candidate.exists())
        .expect("an endless range holds a free name")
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

    /// The shape the Tauri store plugin writes and the benchmark tools'
    /// test profiles use: a flat object with dotted keys.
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
        assert_eq!(directory_names(&dir), ["settings.json"]);
    }

    #[test]
    fn a_failed_save_names_the_file_and_keeps_the_io_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let store = FileSettingsStore::open(&path).expect("opens");
        // A directory where the file belongs makes moving the new file
        // into place fail.
        std::fs::create_dir(&path).expect("mkdir");

        let error = store.save().expect_err("the target is a directory");

        let SettingsStoreError::Save { path: failed, .. } = &error;
        assert_eq!(failed, &path);
        assert!(
            crate::error::find_source::<std::io::Error>(&error).is_some(),
            "{}",
            crate::error::Chain(&error)
        );
        let text = crate::error::Chain(&error).to_string();
        assert!(
            text.starts_with(&format!(
                "save the settings to {}: move the temporary file into place at {}: ",
                path.display(),
                path.display()
            )),
            "{text}"
        );
        // The failed save leaves no temporary file behind.
        assert_eq!(directory_names(&dir), ["settings.json"]);
    }

    /// Core's blocking pool, the update machine and the settings drain all
    /// save through one store. Every save must succeed and the file must
    /// always be one writer's complete output.
    #[test]
    fn concurrent_saves_all_succeed_and_leave_a_parsable_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = std::sync::Arc::new(store_in(&dir));
        let long = "x".repeat(4096);

        let threads: Vec<_> = (0..8)
            .map(|thread| {
                let store = store.clone();
                let long = long.clone();
                std::thread::spawn(move || {
                    for round in 0..200 {
                        let value = if (thread + round) % 2 == 0 {
                            json!(long)
                        } else {
                            json!("short")
                        };
                        store.set("k", value);
                        store.save().expect("every concurrent save succeeds");
                    }
                })
            })
            .collect();
        for handle in threads {
            handle.join().expect("no save panics");
        }

        let written: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
        )
        .expect("the file is valid JSON");
        assert!(written["k"] == json!(long) || written["k"] == json!("short"));
        assert_eq!(directory_names(&dir), ["settings.json"]);
    }

    fn directory_names(dir: &tempfile::TempDir) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .expect("reads the directory")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// The file can hold tokens, so only its owner may read it.
    #[cfg(unix)]
    #[test]
    fn save_leaves_the_settings_file_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let mode = |path: &std::path::Path| {
            std::fs::metadata(path)
                .expect("file exists")
                .permissions()
                .mode()
                & 0o777
        };
        let store = store_in(&dir);

        store.save().expect("saves");
        assert_eq!(mode(&path), 0o600);

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        store.save().expect("saves again");
        assert_eq!(mode(&path), 0o600);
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

    fn recover(dir: &tempfile::TempDir) -> (FileSettingsStore, Option<Recovered>) {
        FileSettingsStore::open_or_recover(dir.path().join("settings.json")).expect("recovers")
    }

    #[test]
    fn an_unparsable_file_is_moved_aside_and_the_store_starts_empty() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{ "a": 1,"#).expect("write fixture");

        let (store, recovered) = recover(&dir);

        let recovered = recovered.expect("the damage is reported");
        assert!(store.keys().is_empty());
        assert!(!path.exists(), "the damaged file is not left in place");
        let name = recovered
            .moved_to
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .into_owned();
        assert!(name.starts_with("settings.json.broken-"), "{name}");
        assert_eq!(recovered.moved_to.parent(), Some(dir.path()));
        assert_eq!(
            std::fs::read_to_string(&recovered.moved_to).expect("kept"),
            r#"{ "a": 1,"#
        );
        assert!(recovered.error.contains("parse"), "{}", recovered.error);
        // The next save writes a fresh file next to the kept one.
        store.set("b", json!(2));
        store.save().expect("saves");
        assert_eq!(store_in(&dir).get("b"), Some(json!(2)));
    }

    #[test]
    fn two_recoveries_in_one_second_keep_both_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let now = chrono::Local::now();

        std::fs::write(&path, "first {").expect("write");
        let first = recover_at(&path, now).expect("recovers").1.expect("moved");
        std::fs::write(&path, "second {").expect("write");
        let second = recover_at(&path, now).expect("recovers").1.expect("moved");

        assert_ne!(first.moved_to, second.moved_to);
        assert_eq!(
            std::fs::read_to_string(&first.moved_to).expect("kept"),
            "first {"
        );
        assert_eq!(
            std::fs::read_to_string(&second.moved_to).expect("kept"),
            "second {"
        );
        assert!(
            second
                .moved_to
                .to_string_lossy()
                .ends_with(&format!("{}-1", now.format("%Y%m%d-%H%M%S"))),
            "{}",
            second.moved_to.display()
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_stays_where_it_is() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        // A directory where the file belongs cannot be read as a file.
        std::fs::create_dir(&path).expect("mkdir");

        assert!(FileSettingsStore::open_or_recover(&path).is_err());

        assert!(path.is_dir());
        assert_eq!(directory_names(&dir), ["settings.json"]);
    }

    #[test]
    fn a_valid_or_missing_file_is_not_a_recovery() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(recover(&dir).1.is_none());

        std::fs::write(dir.path().join("settings.json"), r#"{"a": 1}"#).expect("write");
        let (store, recovered) = recover(&dir);

        assert!(recovered.is_none());
        assert_eq!(store.get("a"), Some(json!(1)));
        assert_eq!(directory_names(&dir), ["settings.json"]);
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
