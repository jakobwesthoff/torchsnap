// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings store
//
// The key-value store behind `settings.json`. `FileSettingsStore` reads
// and writes one flat JSON object whose keys are dotted names
// (`control_channel.enabled`, `gadgets.<id>.<key>`). Releases up to 0.16
// wrote the same shape with camelCase key names; `migrations` renames
// them while the file is read, so their profile carries over.
// =========================================================

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use anyhow::Context;
use jiff::civil;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::error::Cause;

use crate::console::{ThreadKey, ThreadKind};
use crate::settings::migrations;

/// How many unread changes a subscriber may fall behind before it
/// loses the oldest ones.
const CHANGE_CAPACITY: usize = 256;

/// Names one write of a component to the store, so the component can tell
/// the announcements its own write caused from changes made elsewhere.
/// Every tag is different from every other tag of the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WriteTag(u64);

impl WriteTag {
    /// A tag no other call has returned.
    pub fn mint() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// A setting that changed, as announced to subscribers.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingChange {
    pub key: String,
    /// The new value; `Value::Null` when the key is gone.
    pub value: Value,
    /// The write that asked for this announcement, when it tagged it
    /// (`SettingsStore::notify_as`). The value is the store's value when
    /// the announcement went out, which another writer may have stored
    /// since the tagged write.
    pub writer: Option<WriteTag>,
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
    /// subscribers only through `announce` (`notify`, `notify_as`). That
    /// keeps start-up writes of default values quiet.
    fn set(&self, key: &str, value: Value);

    /// Remove `key`. False when it was not set.
    fn delete(&self, key: &str) -> bool;

    fn keys(&self) -> Vec<String>;

    fn entries(&self) -> Vec<(String, Value)>;

    /// Write the store to disk.
    fn save(&self) -> Result<(), SettingsStoreError>;

    /// Send the current value of `key` to every subscriber, tagged with
    /// `writer` when there is one. Announcements of one key reach the
    /// subscribers in the order of their reads, so the last announcement of
    /// a key carries the value the store ends on.
    fn announce(&self, key: &str, writer: Option<WriteTag>);

    /// Send the current value of `key` to every subscriber, without a
    /// writer.
    fn notify(&self, key: &str) {
        self.announce(key, None);
    }

    /// Send the current value of `key` to every subscriber, tagged as an
    /// announcement of the write `writer` names.
    fn notify_as(&self, key: &str, writer: WriteTag) {
        self.announce(key, Some(writer));
    }

    /// Receive the changes announced from now on.
    fn subscribe(&self) -> broadcast::Receiver<SettingChange>;
}

// =========================================================
// FileSettingsStore
// =========================================================

/// Whether a save waits until the operating system has the file on stable
/// storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    /// A save returns after `fsync`, so a power loss right after it keeps
    /// the saved file. What the app runs with.
    Synced,
    /// A save replaces the file atomically but does not wait for the disk.
    /// For tests that look at the file's content or at concurrent saves,
    /// not at what survives a power loss.
    Unsynced,
}

/// A `settings.json` file held in memory.
pub struct FileSettingsStore {
    path: PathBuf,
    durability: Durability,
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
    pub fn open(path: impl Into<PathBuf>, durability: Durability) -> anyhow::Result<Self> {
        let path = path.into();
        let entries = read_entries(&path).map_err(EntriesError::into_error)?;
        Ok(Self::with_entries(path, durability, entries))
    }

    /// [`FileSettingsStore::open`] for a start that must not depend on
    /// the file being intact. A file that does not parse is moved to
    /// `settings.json.broken-<date>-<time>` next to it and the store starts
    /// empty, so the damaged file is neither lost nor overwritten. A file
    /// that cannot be read at all is still an error: it is not known to be
    /// damaged, and moving it would hide a permission problem.
    pub fn open_or_recover(
        path: impl Into<PathBuf>,
        durability: Durability,
    ) -> anyhow::Result<(Self, Option<Recovered>)> {
        recover_at(
            &path.into(),
            durability,
            crate::time::local_time(SystemTime::now()).datetime(),
        )
    }

    /// What a save of this store waits for.
    pub fn durability(&self) -> Durability {
        self.durability
    }

    fn with_entries(
        path: PathBuf,
        durability: Durability,
        entries: BTreeMap<String, Value>,
    ) -> Self {
        let (changes, _) = broadcast::channel(CHANGE_CAPACITY);
        Self {
            path,
            durability,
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
        if self.durability == Durability::Synced {
            staging
                .as_file()
                .sync_all()
                .with_context(|| format!("sync {}", staging.path().display()))?;
        }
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
    let mut entries: BTreeMap<String, Value> = serde_json::from_slice(&bytes).map_err(|e| {
        EntriesError::Unparsable(
            anyhow::Error::new(e)
                .context(format!("parse {} as a flat JSON object", path.display())),
        )
    })?;
    // Every way into the store reads through here, so no reader sees a
    // key an older release wrote. The old names leave the file with the
    // next save.
    let migrated = migrations::run_all(&mut entries);
    if !migrated.is_empty() {
        let thread = ThreadKey::new(ThreadKind::Migration, "settings").to_string();
        log::info!(
            thread = thread.as_str(), path:% = path.display(), migrations = migrated.join(", ").as_str();
            "Migrated the settings in {}: {}",
            path.display(),
            migrated.join(", ")
        );
    }
    Ok(entries)
}

/// What [`FileSettingsStore::open_or_recover`] did about a damaged file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovered {
    /// Where the damaged file is now.
    pub moved_to: PathBuf,
    /// Why it did not parse, the whole chain on one line.
    pub error: String,
}

/// [`FileSettingsStore::open_or_recover`] at a given local time, which
/// names the moved file.
fn recover_at(
    path: &std::path::Path,
    durability: Durability,
    now: civil::DateTime,
) -> anyhow::Result<(FileSettingsStore, Option<Recovered>)> {
    match read_entries(path) {
        Ok(entries) => Ok((
            FileSettingsStore::with_entries(path.to_path_buf(), durability, entries),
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
            let store =
                FileSettingsStore::with_entries(path.to_path_buf(), durability, BTreeMap::new());
            Ok((store, Some(recovered)))
        }
    }
}

/// `<file name>.broken-<YYYYMMDD-HHMMSS>` beside `path`, with `-1`, `-2`
/// appended while that name is taken.
fn free_broken_name(path: &std::path::Path, now: civil::DateTime) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "settings.json".into(), |name| name.to_string_lossy());
    let stamp = now.strftime("%Y%m%d-%H%M%S");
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

    fn announce(&self, key: &str, writer: Option<WriteTag>) {
        // The lock stays held across the send, which never blocks: two
        // announcers of one key then send in the order of their reads, and
        // the last announcement of a key carries the store's value.
        let entries = self.entries.lock().expect("entries lock not poisoned");
        let value = entries.get(key).cloned().unwrap_or(Value::Null);
        // No subscriber is not an error.
        crate::best_effort::discard(
            self.changes.send(SettingChange {
                key: key.to_string(),
                value,
                writer,
            }),
            "the receiver may be gone",
        );
    }

    fn subscribe(&self) -> broadcast::Receiver<SettingChange> {
        self.changes.subscribe()
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
