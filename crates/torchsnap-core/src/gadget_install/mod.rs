// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installing, replacing, undoing and uninstalling user gadgets.
//!
//! Ported from `src-tauri/src/gadget_install` at 08644bdb with the
//! Tauri state, commands and events replaced by plain structs and
//! `watch` channels. Every install arrives through the install queue
//! (`queue.rs`), which stages the archive, offers a review and installs
//! on confirmation, whatever the entry point (settings picker or drop
//! zone, Finder, command line). All operations return
//! `requires_restart: true` because the set of loaded gadgets is frozen
//! after startup; a hot lifecycle path is tracked in
//! `01KPDSVJ5AT6AGXST1JVA5EEVA-install-uninstall-and-reload-gadgets-without-an-app-restart.md`.
//!
//! The logic works on plain values: `InstallPaths` for the filesystem
//! layout, `RegisteredGadgets` for the registry as of startup, and a
//! `SettingsStore` for the settings an uninstall strips. `GadgetInstaller`
//! holds them with the changes made since startup.
//!
//! Install steps (queue request, then `install_staged`):
//!
//! 1. Copy the source into the staging area and open the copy
//!    with `ArchiveSource::open`, which validates the zip and
//!    parses the manifest (`staging::StagingArea::stage`). The
//!    path guard that runs during `Manifest::parse` catches
//!    traversal here. Every later step uses the staged copy, so
//!    the file the user picked can no longer change what lands.
//! 2. Decide from the registry and the changes made since startup
//!    (`decision::decide_install`).
//! 3. Publish the archive as `gadgets/<id>.torchsnap`, either
//!    fresh or as a replace that keeps the current archive as
//!    `.<id>.torchsnap.prev` for undo, and record it in
//!    `PendingChanges`. An archive that is on disk without a
//!    record for its id did not load at startup, and an install
//!    over it is a replace. Replacing never touches the gadget's
//!    data or settings.
//!
//! Uninstall steps:
//!
//! 1. Decide the same way (`decision::decide_uninstall`):
//!    user gadgets, installs made since startup and an archive on
//!    disk that did not load can be removed, built-in, system and
//!    dev gadgets cannot. The Gadgets page offers the last one on
//!    the banner of a failed load (`GadgetInstaller::uninstall_unloaded`).
//! 2. Keep the archive that was on disk at startup, loaded or not,
//!    as the backup for undo, remove any archive installed since
//!    and the directory form, and leave an uninstall marker
//!    (`archive_ops::remove_user_gadget`).
//!    The gadget keeps running until restart, so its state tree,
//!    settings and usage history are deleted by the next startup
//!    (`process_uninstall_markers`), before any gadget loads.
//! 3. Record the uninstall in `PendingChanges`.
//!
//! The start order calls `process_uninstall_markers` before settings and
//! gadget initialisation, then `take_reopen_marker`, `remove_stale_backups`
//! and `StagingArea::sweep`.

pub mod archive_ops;
pub mod arrival;
pub mod decision;
pub mod intake;
pub mod paths;
pub mod pending;
pub mod permission_groups;
pub mod provenance;
pub mod queue;
pub mod registered;
pub mod review;
pub mod staging;
pub mod store;
pub mod submission;

pub use archive_ops::{process_uninstall_markers, remove_stale_backups, take_reopen_marker};
pub use arrival::QueueArrival;
pub use intake::InstallOrigin;
pub use paths::InstallPaths;
pub use pending::PendingChanges;
pub use queue::{InstallQueue, InstallRequestView, QueueContext, RequestId};
pub use registered::RegisteredGadgets;
pub use staging::StagingArea;
pub use submission::{
    Submission, process_in_background, submit_command_line, submit_inputs, submit_picked,
};

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use serde::Serialize;
use tokio::sync::watch;

use decision::{
    InstallDecision, UninstallDecision, VersionRelation, decide_install, decide_uninstall,
    name_problem,
};
use pending::PendingChange;

use crate::wasm::manifest::validate_gadget_id;
use crate::wasm::source::{ArchiveSource, GadgetSource};

// =========================================================
// Response types
// =========================================================

/// Metadata returned after a successful install. The
/// Settings page renders `name` + `version` in a confirmation
/// banner and uses `requires_restart` to decide whether to
/// show the restart prompt. `previous_version` and
/// `version_relation` are set when the install replaced
/// another version of the gadget.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledGadgetInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub previous_version: Option<String>,
    pub version_relation: Option<VersionRelation>,
    pub requires_restart: bool,
}

/// Minimal result for uninstall. Kept as a struct (not a
/// bare `bool`) so future fields (e.g. a list of cleaned-up
/// paths for the UI to surface) can be added without
/// breaking the IPC contract.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub requires_restart: bool,
}

/// Result of undoing an install. `restored_version` is the version
/// back on disk after undoing a replace; `None` means the undone
/// install left no archive for the gadget, or the archive that came back
/// did not load and has no version to read. `requires_restart` is false
/// when the gadget is back to what loaded at startup.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub restored_version: Option<String>,
    pub requires_restart: bool,
}

// =========================================================
// Pending overview
// =========================================================

/// A gadget with a change that waits for a restart, as the settings
/// panel lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingGadget {
    pub kind: pending::PendingKind,
    pub name: String,
    pub description: String,
    /// The version on disk, which loads after the restart. `None` once
    /// the gadget is uninstalled.
    pub version: Option<String>,
    /// The version that runs until the restart, if one runs.
    pub previous_version: Option<String>,
}

/// Every pending change with what the settings list shows for it.
/// Names and versions of installed archives come from their manifests;
/// an uninstalled gadget is described by its startup registration.
fn pending_overview(
    pending: &PendingChanges,
    registered: &RegisteredGadgets,
) -> HashMap<String, PendingGadget> {
    pending
        .overview()
        .into_iter()
        .filter_map(|(id, kind)| {
            let running = match registered.get(&id) {
                Some(registered::Registration::User { manifest, .. }) => Some(manifest.as_ref()),
                _ => None,
            };
            let on_disk = pending.get(&id).and_then(PendingChange::manifest);
            let previous_version = match kind {
                pending::PendingKind::Installed => None,
                _ => running.map(|manifest| manifest.gadget.version.clone()),
            };
            let (name, description) = match on_disk.or(running) {
                Some(described) => (
                    described.gadget.name.clone(),
                    described.gadget.description.clone(),
                ),
                // The archive of an uninstalled gadget that never loaded
                // has no readable manifest, so only its id names it.
                None if kind == pending::PendingKind::Uninstalled => (id.clone(), String::new()),
                None => return None,
            };
            Some((
                id,
                PendingGadget {
                    kind,
                    name,
                    description,
                    version: on_disk.map(|manifest| manifest.gadget.version.clone()),
                    previous_version,
                },
            ))
        })
        .collect()
}

// =========================================================
// GadgetInstaller
// =========================================================

/// The install state one process shares: where gadgets live, what was
/// registered at startup, and the changes made since. The settings
/// screens call `uninstall` and `undo`, the install queue calls
/// `install_staged` through its context, and every change is published
/// on the `watch` of `subscribe_pending`.
///
/// Every operation does file work. Callers run them on a background
/// executor, not on the UI thread.
pub struct GadgetInstaller {
    paths: InstallPaths,
    registered: RegisteredGadgets,
    pending: Mutex<PendingChanges>,
    overview: watch::Sender<HashMap<String, PendingGadget>>,
}

impl GadgetInstaller {
    pub fn new(paths: InstallPaths, registered: RegisteredGadgets) -> Arc<Self> {
        Arc::new(Self {
            paths,
            registered,
            pending: Mutex::new(PendingChanges::default()),
            overview: watch::channel(HashMap::new()).0,
        })
    }

    pub fn paths(&self) -> &InstallPaths {
        &self.paths
    }

    pub fn registered(&self) -> &RegisteredGadgets {
        &self.registered
    }

    /// Uninstall a user-installed gadget. Rejects built-in, system and
    /// dev gadgets.
    pub fn uninstall(&self, gadget_id: &str) -> anyhow::Result<UninstallResult> {
        let mut pending = self.lock_pending();
        let result = uninstall(&self.paths, &self.registered, &mut pending, gadget_id);
        self.publish(&pending);
        result
    }

    /// Uninstall the gadget whose archive failed to load, named by the
    /// path of the failure. The path must be `gadgets/<id>.torchsnap`.
    /// The id is the file stem, which the loader does not tie to the
    /// manifest's id, so an id that a loaded gadget runs under or that
    /// has a change waiting is refused: removing the archive of the name
    /// would otherwise remove the data of that other gadget at restart.
    pub fn uninstall_unloaded(&self, path: &Path) -> anyhow::Result<UninstallResult> {
        let gadget_id = self.paths.unloaded_archive_id(path).with_context(|| {
            format!(
                "`{}` is not a gadget archive in the gadgets directory",
                path.display()
            )
        })?;
        let mut pending = self.lock_pending();
        if self.registered.get(&gadget_id).is_some() {
            anyhow::bail!("a gadget with the id `{gadget_id}` is loaded, so this file is not it");
        }
        if pending.get(&gadget_id).is_some() {
            anyhow::bail!("a change for `{gadget_id}` is waiting for a restart");
        }
        // The uninstall deletes the directory form of the id for good, and
        // an undo cannot bring it back.
        let directory = self.paths.directory(&gadget_id);
        if std::fs::symlink_metadata(&directory).is_ok() {
            anyhow::bail!(
                "`{}` exists next to the archive; remove it by hand before uninstalling",
                directory.display()
            );
        }
        let result = uninstall_with(
            &self.paths,
            &self.registered,
            &mut pending,
            &gadget_id,
            true,
        );
        self.publish(&pending);
        result
    }

    /// Undo the install, replace or uninstall of `gadget_id` made in
    /// this session.
    pub fn undo(&self, gadget_id: &str) -> anyhow::Result<UndoResult> {
        let mut pending = self.lock_pending();
        let result = undo(&self.paths, &self.registered, &mut pending, gadget_id);
        self.publish(&pending);
        result
    }

    /// Changes made since startup that wait for a restart, keyed by
    /// gadget id. The restart bar counts its entries.
    pub fn pending_overview(&self) -> HashMap<String, PendingGadget> {
        pending_overview(&self.lock_pending(), &self.registered)
    }

    /// The pending overview now and after each change to it.
    pub fn subscribe_pending(&self) -> watch::Receiver<HashMap<String, PendingGadget>> {
        self.overview.subscribe()
    }

    /// Leave the reopen marker, then call `relaunch`, which replaces the
    /// process. The next start finds the marker with `take_reopen_marker`
    /// and opens Settings on the Gadgets section, where the list shows
    /// the applied changes. A marker that cannot be written only costs
    /// that reopened window, so the relaunch goes ahead.
    pub fn restart_to_apply(
        &self,
        relaunch: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        if let Err(e) = archive_ops::write_reopen_marker(&self.paths) {
            log::warn!("failed to leave the reopen marker for Settings: {e:#}");
        }
        relaunch().context("relaunch to apply the gadget changes")
    }

    /// Lock order: the install queue lock, then this one.
    pub(crate) fn lock_pending(&self) -> MutexGuard<'_, PendingChanges> {
        self.pending
            .lock()
            .expect("pending changes lock is never poisoned")
    }

    /// Announce `pending` as the current overview. Callers hold the
    /// lock, so overviews reach subscribers in the order of the changes.
    pub(crate) fn publish(&self, pending: &PendingChanges) {
        self.overview
            .send_replace(pending_overview(pending, &self.registered));
    }
}

// =========================================================
// Install
// =========================================================

fn install_staged(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    staged: &staging::StagedArchive,
) -> anyhow::Result<InstalledGadgetInfo> {
    let manifest = staged.manifest().clone();
    let gadget_id = manifest.gadget.id.as_str().to_string();

    let decision = decide_install(
        registered.get(&gadget_id),
        pending.get(&gadget_id),
        &manifest,
    );

    if !matches!(decision, InstallDecision::Reject { .. })
        && let Some(reason) = name_problem(registered, pending, &manifest)
    {
        anyhow::bail!(reason);
    }

    let (previous_version, version_relation) = match decision {
        InstallDecision::Reject { reason, .. } => anyhow::bail!(reason),
        InstallDecision::Fresh => {
            // Without a record for the id, an archive on disk is the one
            // that did not load at startup. It becomes the backup, so an
            // undo brings it back instead of leaving nothing.
            let unloaded = pending.get(&gadget_id).is_none() && archive_present(paths, &gadget_id);
            if unloaded {
                archive_ops::publish_replace(paths, staged.path(), &gadget_id)
                    .with_context(|| format!("replace `{gadget_id}` with the new version"))?;
                pending.record_replace(&gadget_id, None, manifest.clone());
            } else {
                archive_ops::publish_fresh(paths, staged.path(), &gadget_id)
                    .with_context(|| format!("install `{gadget_id}`"))?;
                pending.record_install(&gadget_id, manifest.clone());
            }
            (None, None)
        }
        InstallDecision::Replace { previous, relation } => {
            archive_ops::publish_replace(paths, staged.path(), &gadget_id)
                .with_context(|| format!("replace `{gadget_id}` with the new version"))?;
            pending.record_replace(&gadget_id, Some(&previous.gadget.version), manifest.clone());
            (Some(previous.gadget.version), Some(relation))
        }
    };

    Ok(InstalledGadgetInfo {
        id: gadget_id,
        name: manifest.gadget.name,
        version: manifest.gadget.version,
        previous_version,
        version_relation,
        requires_restart: true,
    })
}

// =========================================================
// Undo
// =========================================================

/// Reverse the install, replace or uninstall of `gadget_id` made in
/// this session. The backup written by the first replace decides what
/// comes back; without one, the install was fresh and its archive
/// is removed.
fn undo(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    gadget_id: &str,
) -> anyhow::Result<UndoResult> {
    let Some(change) = pending.get(gadget_id).cloned() else {
        anyhow::bail!("nothing to undo for `{gadget_id}` in this session");
    };

    let restored_version = match change {
        // The backup is the archive that loaded at startup, so the
        // startup state is back and nothing is pending any more.
        PendingChange::Replaced { .. } => {
            archive_ops::restore_backup(paths, gadget_id)
                .with_context(|| format!("restore the backup of `{gadget_id}`"))?;
            pending.forget(gadget_id);
            restored_version(paths, registered, gadget_id)?
        }
        // A backup here is the first install of this session, replaced
        // since; without one the install was the only one and goes.
        PendingChange::Installed { .. } => {
            if archive_ops::restore_backup(paths, gadget_id)
                .with_context(|| format!("restore the backup of `{gadget_id}`"))?
            {
                let manifest = manifest_on_disk(paths, gadget_id)
                    .with_context(|| format!("read the manifest of the restored `{gadget_id}`"))?;
                let version = manifest.gadget.version.clone();
                pending.record_install(gadget_id, manifest);
                Some(version)
            } else {
                archive_ops::remove_archive(paths, gadget_id)
                    .with_context(|| format!("remove the archive of `{gadget_id}`"))?;
                pending.forget(gadget_id);
                None
            }
        }
        // Back to "uninstalled": the startup archive stays in its backup
        // and the uninstall marker stays in place.
        PendingChange::Reinstalled { .. } => {
            archive_ops::remove_archive(paths, gadget_id)
                .with_context(|| format!("remove the archive of `{gadget_id}`"))?;
            // A reinstall only follows an uninstall, which left the backup
            // and the marker, whether or not the gadget had loaded.
            pending.record_uninstall(gadget_id, true);
            None
        }
        // Uninstall kept the startup archive as a backup; putting it back
        // and removing the marker leaves nothing for the next start.
        PendingChange::Uninstalled => {
            if !archive_ops::restore_backup(paths, gadget_id)
                .with_context(|| format!("restore the backup of `{gadget_id}`"))?
            {
                anyhow::bail!(
                    "the uninstall of `{gadget_id}` cannot be undone: it was installed as a directory, which is not kept"
                );
            }
            archive_ops::remove_marker(paths, gadget_id)
                .with_context(|| format!("remove the uninstall marker of `{gadget_id}`"))?;
            pending.forget(gadget_id);
            restored_version(paths, registered, gadget_id)?
        }
    };

    // Anything still recorded for the gadget (an earlier install, or
    // an uninstall that a reinstall had covered) only takes effect on
    // restart; without a record the startup state is back.
    Ok(UndoResult {
        restored_version,
        requires_restart: pending.get(gadget_id).is_some(),
    })
}

/// The version of the archive that an undo put back. An archive that did
/// not load at startup is not read: its manifest is why it did not load.
fn restored_version(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    gadget_id: &str,
) -> anyhow::Result<Option<String>> {
    if registered.get(gadget_id).is_none() {
        return Ok(None);
    }
    let manifest = manifest_on_disk(paths, gadget_id)
        .with_context(|| format!("read the manifest of the restored `{gadget_id}`"))?;
    Ok(Some(manifest.gadget.version))
}

fn manifest_on_disk(
    paths: &InstallPaths,
    gadget_id: &str,
) -> anyhow::Result<crate::wasm::manifest::Manifest> {
    Ok(ArchiveSource::open(paths.archive(gadget_id))
        .context("read the restored archive")?
        .manifest()
        .clone())
}

// =========================================================
// Uninstall
// =========================================================

/// Whether `gadgets/<id>.torchsnap` is on disk, as a file or as a link to
/// one. The id is checked first: it becomes a path, and an id that is not
/// a valid gadget id may climb out of the gadgets directory. A link counts
/// because discovery loads through links and every operation here moves or
/// removes the link itself; a directory of that name is not an archive.
fn archive_present(paths: &InstallPaths, gadget_id: &str) -> bool {
    validate_gadget_id(gadget_id).is_ok()
        && std::fs::symlink_metadata(paths.archive(gadget_id))
            .is_ok_and(|metadata| !metadata.is_dir())
}

fn uninstall(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    gadget_id: &str,
) -> anyhow::Result<UninstallResult> {
    uninstall_with(paths, registered, pending, gadget_id, false)
}

/// `unloaded_ok` lets an archive on disk without a registration or a
/// record be uninstalled: the gadgets that did not load.
fn uninstall_with(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    gadget_id: &str,
    unloaded_ok: bool,
) -> anyhow::Result<UninstallResult> {
    let registration = registered.get(gadget_id);
    let change = pending.get(gadget_id);
    let archive_present = unloaded_ok && archive_present(paths, gadget_id);
    match decide_uninstall(registration, change, gadget_id, archive_present) {
        UninstallDecision::Allowed => {}
        UninstallDecision::Reject(message) => anyhow::bail!(message),
    }

    // Whether the archive that was on disk at startup is in play: it is
    // kept as the backup and the gadget's data waits for the marker. That
    // holds for a gadget that loaded, and for an archive that did not
    // load, which shows as an archive without a registration or a record,
    // or as a record other than a plain install of this session.
    let startup_archive = registration.is_some()
        || (change.is_none() && archive_present)
        || change.is_some_and(|change| !matches!(change, PendingChange::Installed { .. }));
    let removal = archive_ops::remove_user_gadget(paths, gadget_id, startup_archive)
        .with_context(|| format!("uninstall `{gadget_id}`"))?;
    // A registered user gadget without `<id>.torchsnap` means the
    // file on disk does not match its manifest id (a renamed or
    // hand-placed archive). Its state is still cleaned up, but the
    // stray archive would load again after restart, so this is
    // worth a trace.
    if !removal.archive_removed && !removal.directory_removed {
        log::warn!(
            "uninstall of `{gadget_id}` found neither `{}` nor `{}`",
            paths.archive(gadget_id).display(),
            paths.directory(gadget_id).display()
        );
    }

    pending.record_uninstall(gadget_id, startup_archive);

    Ok(UninstallResult {
        requires_restart: true,
    })
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadget_install::registered::Registration;
    use crate::wasm::manifest::Manifest;
    use crate::wasm::manifest::test_helpers::{
        archive_with_manifest, write_archive_without_manifest,
    };

    fn temp_paths() -> (tempfile::TempDir, InstallPaths) {
        let root = tempfile::tempdir().expect("create temp app data dir");
        let paths = InstallPaths::new(root.path());
        (root, paths)
    }

    /// Stage `archive_path` next to the test's gadgets dir and install
    /// the staged copy, the way a confirmed queue request does.
    fn install(
        paths: &InstallPaths,
        registered: &RegisteredGadgets,
        pending: &mut PendingChanges,
        archive_path: &Path,
    ) -> anyhow::Result<InstalledGadgetInfo> {
        let staging = StagingArea::new(paths.gadgets_dir.with_file_name("install-staging"));
        install_via(paths, registered, pending, &staging, archive_path)
    }

    fn install_via(
        paths: &InstallPaths,
        registered: &RegisteredGadgets,
        pending: &mut PendingChanges,
        staging: &StagingArea,
        archive_path: &Path,
    ) -> anyhow::Result<InstalledGadgetInfo> {
        let staged = staging.stage(archive_path)?;
        let result = install_staged(paths, registered, pending, &staged);
        staged.discard();
        result
    }

    fn manifest_of(archive: &Path) -> Manifest {
        ArchiveSource::open(archive)
            .expect("fixture archive opens")
            .manifest()
            .clone()
    }

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .map(|entry| {
                        entry
                            .expect("read dir entry")
                            .file_name()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Place a user gadget on disk the way a previous session left it,
    /// with some data in its home tree, and return its registration.
    fn registered_user_gadget(paths: &InstallPaths, id: &str, version: &str) -> RegisteredGadgets {
        let (_src, archive) = archive_with_manifest(id, version, "");
        std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
        std::fs::copy(&archive, paths.archive(id)).expect("place installed archive");
        std::fs::create_dir_all(paths.home(id)).expect("create gadget home");
        std::fs::write(paths.home(id).join("storage.sqlite3"), b"db").expect("write gadget data");
        RegisteredGadgets::from_entries([(
            id.to_string(),
            Registration::User {
                manifest: Box::new(manifest_of(&archive)),
                is_directory: false,
            },
        )])
    }

    // =========================================================
    // Fresh install
    // =========================================================

    #[test]
    fn install_publishes_the_archive_under_its_manifest_id() {
        let (_root, paths) = temp_paths();
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

        let info = install(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            &archive,
        )
        .expect("install should succeed");

        assert_eq!(info.id, "weather");
        assert_eq!(info.version, "1.4.0");
        assert_eq!(info.previous_version, None);
        assert_eq!(info.version_relation, None);
        assert!(info.requires_restart);
        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
        assert_eq!(
            std::fs::read(paths.archive("weather")).expect("published archive"),
            std::fs::read(&archive).expect("source archive")
        );
    }

    /// What a previous session left for a gadget that no longer loads: an
    /// archive whose manifest breaks a rule (the version is no semantic
    /// version), and data in the gadget's home. Returns the archive's
    /// bytes.
    fn unloaded_gadget(paths: &InstallPaths, id: &str) -> Vec<u8> {
        let (_src, broken) = archive_with_manifest(id, "nightly", "");
        assert!(
            ArchiveSource::open(&broken).is_err(),
            "the fixture archive must not load"
        );
        std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
        std::fs::copy(&broken, paths.archive(id)).expect("place installed archive");
        std::fs::create_dir_all(paths.home(id)).expect("create gadget home");
        std::fs::write(paths.home(id).join("storage.sqlite3"), b"db").expect("write gadget data");
        std::fs::read(&broken).expect("read the broken archive")
    }

    fn data_kept(paths: &InstallPaths, id: &str) -> bool {
        std::fs::read(paths.home(id).join("storage.sqlite3")).is_ok_and(|data| data == b"db")
    }

    /// Installing a new version over a gadget that no longer loads takes
    /// the place of its archive, keeps the old archive as the backup and
    /// keeps the gadget's data.
    #[test]
    fn install_over_a_gadget_whose_manifest_no_longer_loads_keeps_its_archive_as_the_backup() {
        let (_root, paths) = temp_paths();
        let broken = unloaded_gadget(&paths, "weather");
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
        let mut pending = PendingChanges::default();

        let info = install(
            &paths,
            &RegisteredGadgets::default(),
            &mut pending,
            &archive,
        )
        .expect("the install goes through");

        assert_eq!(info.version, "1.4.0");
        assert_eq!(info.previous_version, None);
        assert_eq!(
            dir_entries(&paths.gadgets_dir),
            vec![".weather.torchsnap.prev", "weather.torchsnap"]
        );
        assert_eq!(
            std::fs::read(paths.archive("weather")).expect("published archive"),
            std::fs::read(&archive).expect("source archive")
        );
        assert_eq!(
            std::fs::read(paths.backup("weather")).expect("the backup"),
            broken
        );
        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Replaced { .. })
        ));
        assert!(data_kept(&paths, "weather"));
    }

    #[test]
    fn install_rejects_ids_owned_by_other_source_kinds() {
        let cases = [
            (
                Registration::Builtin,
                "A built-in gadget with id `weather` already exists",
            ),
            (
                Registration::System,
                "A bundled gadget with id `weather` ships with Torchsnap",
            ),
            (
                Registration::Dev,
                "A development gadget with id `weather` is loaded from the repository",
            ),
        ];
        for (registration, expected) in cases {
            let (_root, paths) = temp_paths();
            let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
            let registry = RegisteredGadgets::from_entries([("weather".to_string(), registration)]);

            let error = install(&paths, &registry, &mut PendingChanges::default(), &archive)
                .expect_err("install over an existing id should fail");

            assert!(format!("{error:#}").contains(expected), "`{error:#}`");
            assert!(dir_entries(&paths.gadgets_dir).is_empty());
        }
    }

    #[test]
    fn install_rejects_a_name_that_looks_like_an_installed_gadget_and_publishes_nothing() {
        let (_root, paths) = temp_paths();
        // The installed gadget is "Gadget weather"; the incoming one
        // takes the same name under another id, with a Cyrillic letter.
        let (_first, installed) = archive_with_manifest("weather", "1.0.0", "");
        let registry = RegisteredGadgets::from_entries([(
            "weather".to_string(),
            Registration::User {
                manifest: Box::new(manifest_of(&installed)),
                is_directory: false,
            },
        )]);
        let manifest = r#"
            [gadget]
            id = "shell"
            name = "Gadget w\u0435ather"
            description = "Look-alike"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
        "#;
        let (_second, renamed) = crate::wasm::manifest::test_helpers::write_archive(
            manifest,
            &[("gadget.wasm", b"fake wasm")],
        );

        let error = install(&paths, &registry, &mut PendingChanges::default(), &renamed)
            .expect_err("a look-alike name is refused");

        assert!(
            format!("{error:#}").contains("looks like \"Gadget weather\""),
            "`{error:#}`"
        );
        assert!(dir_entries(&paths.gadgets_dir).is_empty());
    }

    #[test]
    fn install_rejects_a_file_that_is_not_a_zip() {
        let (_root, paths) = temp_paths();
        let source = tempfile::tempdir().expect("create source dir");
        let not_a_zip = source.path().join("weather.torchsnap");
        std::fs::write(&not_a_zip, b"definitely not a zip").expect("write source file");

        let result = install(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            &not_a_zip,
        );

        assert!(result.is_err());
        assert!(dir_entries(&paths.gadgets_dir).is_empty());
    }

    #[test]
    fn install_rejects_an_archive_without_manifest() {
        let (_root, paths) = temp_paths();
        let (_src, archive) = write_archive_without_manifest(&[("README.md", b"no manifest here")]);

        let result = install(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            &archive,
        );

        assert!(result.is_err());
        assert!(dir_entries(&paths.gadgets_dir).is_empty());
    }

    // =========================================================
    // Replace
    // =========================================================

    #[test]
    fn installing_another_version_replaces_and_keeps_the_data() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");

        let info = install(&paths, &registry, &mut PendingChanges::default(), &v2)
            .expect("replace should succeed");

        assert_eq!(info.version, "2.0.0");
        assert_eq!(info.previous_version.as_deref(), Some("1.0.0"));
        assert_eq!(info.version_relation, Some(VersionRelation::Upgrade));
        assert_eq!(
            manifest_of(&paths.archive("weather")).gadget.version,
            "2.0.0"
        );
        assert!(paths.home("weather").join("storage.sqlite3").exists());
    }

    #[test]
    fn a_pending_install_can_be_replaced_before_restart() {
        let (_root, paths) = temp_paths();
        let registry = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
        let (_b, v2) = archive_with_manifest("weather", "1.1.0", "");
        install(&paths, &registry, &mut pending, &v1).expect("fresh install");

        let info =
            install(&paths, &registry, &mut pending, &v2).expect("replace of pending install");

        assert_eq!(info.previous_version.as_deref(), Some("1.0.0"));
        assert_eq!(
            manifest_of(&paths.archive("weather")).gadget.version,
            "1.1.0"
        );
    }

    #[test]
    fn replace_is_rejected_for_a_gadget_installed_as_a_directory() {
        let (_root, paths) = temp_paths();
        let (_src, v1) = archive_with_manifest("weather", "1.0.0", "");
        std::fs::create_dir_all(paths.directory("weather")).expect("create directory form");
        let registry = RegisteredGadgets::from_entries([(
            "weather".to_string(),
            Registration::User {
                manifest: Box::new(manifest_of(&v1)),
                is_directory: true,
            },
        )]);
        let (_b, v2) = archive_with_manifest("weather", "2.0.0", "");

        let error = install(&paths, &registry, &mut PendingChanges::default(), &v2)
            .expect_err("replace over a directory form should fail");

        assert!(format!("{error:#}").contains("installed as a directory"));
        assert!(!paths.archive("weather").exists());
    }

    // =========================================================
    // Undo
    // =========================================================

    #[test]
    fn undo_of_a_replace_restores_the_running_version() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
        install(&paths, &registry, &mut pending, &v2).expect("replace");

        let undone = undo(&paths, &registry, &mut pending, "weather").expect("undo should succeed");

        assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
        assert_eq!(
            manifest_of(&paths.archive("weather")).gadget.version,
            "1.0.0"
        );
        assert!(pending.get("weather").is_none());
        // The version that loaded at startup is back on disk.
        assert!(!undone.requires_restart);
    }

    #[test]
    fn undo_of_a_fresh_install_removes_it() {
        let (_root, paths) = temp_paths();
        let registry = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_src, v1) = archive_with_manifest("weather", "1.0.0", "");
        install(&paths, &registry, &mut pending, &v1).expect("fresh install");

        let undone = undo(&paths, &registry, &mut pending, "weather").expect("undo should succeed");

        assert_eq!(undone.restored_version, None);
        assert!(!paths.archive("weather").exists());
        assert!(pending.get("weather").is_none());
        assert!(!undone.requires_restart);
    }

    #[test]
    fn undo_of_a_replaced_pending_install_restores_the_first_install() {
        let (_root, paths) = temp_paths();
        let registry = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
        let (_b, v2) = archive_with_manifest("weather", "1.1.0", "");
        install(&paths, &registry, &mut pending, &v1).expect("fresh install");
        install(&paths, &registry, &mut pending, &v2).expect("replace");

        let undone = undo(&paths, &registry, &mut pending, "weather").expect("undo should succeed");

        assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
        // The first install is still new since startup.
        assert!(undone.requires_restart);
        assert!(matches!(
            pending.get("weather").and_then(pending::PendingChange::manifest),
            Some(m) if m.gadget.version == "1.0.0"
        ));
    }

    #[test]
    fn undo_of_a_reinstall_after_uninstall_returns_to_uninstalled() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        uninstall(&paths, &registry, &mut pending, "weather").expect("uninstall");
        let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
        install(&paths, &registry, &mut pending, &v2).expect("reinstall");

        let undone = undo(&paths, &registry, &mut pending, "weather").expect("undo should succeed");

        // The uninstall from before the reinstall still waits for a restart.
        assert!(undone.requires_restart);
        assert!(!paths.archive("weather").exists());
        assert!(paths.uninstall_marker("weather").exists());
        assert!(matches!(
            pending.get("weather"),
            Some(pending::PendingChange::Uninstalled)
        ));
    }

    #[test]
    fn undo_of_an_uninstall_brings_the_gadget_back() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        uninstall(&paths, &registry, &mut pending, "weather").expect("uninstall");

        let undone = undo(&paths, &registry, &mut pending, "weather").expect("undo should succeed");

        assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
        assert!(!undone.requires_restart);
        assert_eq!(
            manifest_of(&paths.archive("weather")).gadget.version,
            "1.0.0"
        );
        assert!(!paths.uninstall_marker("weather").exists());
        assert!(pending.get("weather").is_none());
    }

    #[test]
    fn undo_of_an_uninstall_after_a_replace_returns_to_the_startup_version() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
        install(&paths, &registry, &mut pending, &v2).expect("replace");
        uninstall(&paths, &registry, &mut pending, "weather").expect("uninstall");

        let undone = undo(&paths, &registry, &mut pending, "weather").expect("undo should succeed");

        assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
        assert!(pending.get("weather").is_none());
    }

    #[test]
    fn undo_without_a_change_in_this_session_is_rejected() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");

        let error = undo(&paths, &registry, &mut PendingChanges::default(), "weather")
            .expect_err("nothing to undo");

        assert!(format!("{error:#}").contains("nothing to undo"));
    }

    // =========================================================
    // Uninstall
    // =========================================================

    #[test]
    fn uninstall_removes_both_forms_and_defers_the_state_cleanup() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        std::fs::create_dir_all(paths.directory("weather")).expect("create directory form");

        let result = uninstall(&paths, &registry, &mut PendingChanges::default(), "weather")
            .expect("uninstall should succeed");

        assert!(result.requires_restart);
        assert_eq!(
            dir_entries(&paths.gadgets_dir),
            vec![".weather.torchsnap.prev", ".weather.uninstall"]
        );
        assert!(paths.home("weather").join("storage.sqlite3").exists());
    }

    #[test]
    fn uninstall_rejects_unknown_ids_and_non_user_gadgets() {
        let (_root, paths) = temp_paths();
        let registry = RegisteredGadgets::from_entries([(
            "clipboard-manager".to_string(),
            Registration::Builtin,
        )]);

        let unknown = uninstall(&paths, &registry, &mut PendingChanges::default(), "weather")
            .expect_err("unknown id");
        assert!(format!("{unknown:#}").contains("unknown gadget id `weather`"));

        let builtin = uninstall(
            &paths,
            &registry,
            &mut PendingChanges::default(),
            "clipboard-manager",
        )
        .expect_err("builtin");
        assert!(format!("{builtin:#}").contains("only user-installed gadgets can be uninstalled"));
    }

    // =========================================================
    // Changes before restart
    // =========================================================

    #[test]
    fn a_gadget_installed_in_this_session_can_be_uninstalled_again() {
        let (_root, paths) = temp_paths();
        let registry = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
        install(&paths, &registry, &mut pending, &archive).expect("install should succeed");

        uninstall(&paths, &registry, &mut pending, "weather")
            .expect("uninstall of a pending install should succeed");

        assert!(!paths.archive("weather").exists());
        assert!(pending.get("weather").is_none());
        // With the record gone, the same file installs fresh again.
        let info =
            install(&paths, &registry, &mut pending, &archive).expect("reinstall should succeed");
        assert_eq!(info.previous_version, None);
    }

    #[test]
    fn an_uninstalled_gadget_can_be_reinstalled_before_restart() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        uninstall(&paths, &registry, &mut pending, "weather").expect("uninstall should succeed");
        let (_src, archive) = archive_with_manifest("weather", "1.5.0", "");

        let info = install(&paths, &registry, &mut pending, &archive)
            .expect("reinstall after uninstall should succeed");

        assert_eq!(info.version, "1.5.0");
        assert_eq!(info.previous_version, None);
        assert!(paths.archive("weather").exists());
    }

    #[test]
    fn a_second_uninstall_before_restart_asks_for_a_restart() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        uninstall(&paths, &registry, &mut pending, "weather").expect("uninstall should succeed");

        let error = uninstall(&paths, &registry, &mut pending, "weather")
            .expect_err("a second uninstall should be rejected");

        assert!(format!("{error:#}").contains("already uninstalled"));
    }

    // =========================================================
    // Staging
    // =========================================================

    #[test]
    fn install_leaves_no_staged_copy_behind() {
        let (root, paths) = temp_paths();
        let staging = StagingArea::new(root.path().join("install-staging"));
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

        install_via(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            &staging,
            &archive,
        )
        .expect("install should succeed");

        assert!(dir_entries(&root.path().join("install-staging")).is_empty());
    }

    #[test]
    fn a_rejected_install_leaves_no_staged_copy_behind() {
        let (root, paths) = temp_paths();
        let staging = StagingArea::new(root.path().join("install-staging"));
        let (_src, archive) = archive_with_manifest("clipboard-manager", "1.0.0", "");
        let registry = RegisteredGadgets::from_entries([(
            "clipboard-manager".to_string(),
            Registration::Builtin,
        )]);

        install_via(
            &paths,
            &registry,
            &mut PendingChanges::default(),
            &staging,
            &archive,
        )
        .expect_err("builtin id must be rejected");

        assert!(dir_entries(&root.path().join("install-staging")).is_empty());
    }

    // =========================================================
    // Pending overview
    // =========================================================

    #[test]
    fn the_pending_overview_names_each_gadget_and_its_versions() {
        let (_root, paths) = temp_paths();
        let mut registry = registered_user_gadget(&paths, "weather", "1.0.0");
        registry = RegisteredGadgets::from_entries([
            (
                "weather".to_string(),
                registry.get("weather").cloned().expect("registered"),
            ),
            (
                "zerotier".to_string(),
                registered_user_gadget(&paths, "zerotier", "0.1.0")
                    .get("zerotier")
                    .cloned()
                    .expect("registered"),
            ),
        ]);
        let mut pending = PendingChanges::default();
        let (_a, weather_v2) = archive_with_manifest("weather", "2.0.0", "");
        let (_b, calendar) = archive_with_manifest("calendar", "1.0.0", "");
        install(&paths, &registry, &mut pending, &weather_v2).expect("replace");
        install(&paths, &registry, &mut pending, &calendar).expect("fresh install");
        uninstall(&paths, &registry, &mut pending, "zerotier").expect("uninstall");

        let overview = pending_overview(&pending, &registry);

        let weather = &overview["weather"];
        assert_eq!(weather.kind, pending::PendingKind::Replaced);
        assert_eq!(weather.version.as_deref(), Some("2.0.0"));
        assert_eq!(weather.previous_version.as_deref(), Some("1.0.0"));

        let calendar = &overview["calendar"];
        assert_eq!(calendar.kind, pending::PendingKind::Installed);
        assert_eq!(calendar.name, "Gadget calendar");
        assert_eq!(calendar.version.as_deref(), Some("1.0.0"));
        assert_eq!(calendar.previous_version, None);

        let zerotier = &overview["zerotier"];
        assert_eq!(zerotier.kind, pending::PendingKind::Uninstalled);
        assert_eq!(zerotier.version, None);
        assert_eq!(zerotier.previous_version.as_deref(), Some("0.1.0"));

        assert_eq!(
            serde_json::to_value(zerotier).expect("serializes"),
            serde_json::json!({
                "kind": "uninstalled",
                "name": "Gadget zerotier",
                "description": "Test gadget zerotier",
                "version": null,
                "previousVersion": "0.1.0"
            })
        );
    }

    // =========================================================
    // GadgetInstaller
    // =========================================================

    #[test]
    fn the_installer_publishes_the_overview_after_uninstall_and_undo() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let installer = GadgetInstaller::new(paths, registry);
        let mut overview = installer.subscribe_pending();
        assert!(overview.borrow_and_update().is_empty());

        installer.uninstall("weather").expect("uninstall");

        assert!(overview.has_changed().expect("installer is alive"));
        assert_eq!(
            overview.borrow_and_update()["weather"].kind,
            pending::PendingKind::Uninstalled
        );
        assert_eq!(installer.pending_overview().len(), 1);

        installer.undo("weather").expect("undo");

        assert!(overview.has_changed().expect("installer is alive"));
        assert!(overview.borrow_and_update().is_empty());
    }

    #[test]
    fn a_rejected_uninstall_leaves_the_overview_empty() {
        let (_root, paths) = temp_paths();
        let installer = GadgetInstaller::new(paths, RegisteredGadgets::default());

        installer.uninstall("weather").expect_err("unknown id");

        assert!(installer.pending_overview().is_empty());
    }

    // =========================================================
    // Restart to apply
    // =========================================================

    #[test]
    fn restart_leaves_the_reopen_marker_before_it_relaunches() {
        let (_root, paths) = temp_paths();
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
        let mut marker_seen_by_relaunch = false;

        installer
            .restart_to_apply(|| {
                marker_seen_by_relaunch = paths.reopen_settings_marker.exists();
                Ok(())
            })
            .expect("restart");

        assert!(marker_seen_by_relaunch);
    }

    #[test]
    fn the_reopen_marker_is_consumed_once_at_the_next_start() {
        let (_root, paths) = temp_paths();
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
        installer.restart_to_apply(|| Ok(())).expect("restart");

        assert!(take_reopen_marker(&paths).expect("first start"));
        assert!(!take_reopen_marker(&paths).expect("second start"));
        assert!(!paths.reopen_settings_marker.exists());
    }

    #[test]
    fn a_start_without_a_restart_finds_no_reopen_marker() {
        let (_root, paths) = temp_paths();

        assert!(!take_reopen_marker(&paths).expect("start"));
    }

    #[test]
    fn a_marker_that_cannot_be_written_does_not_stop_the_relaunch() {
        let (root, _) = temp_paths();
        // The app data directory is a regular file, so nothing can be
        // created below it.
        let blocked = root.path().join("blocked");
        std::fs::write(&blocked, b"").expect("write blocker");
        let installer =
            GadgetInstaller::new(InstallPaths::new(&blocked), RegisteredGadgets::default());
        let mut relaunched = false;

        installer
            .restart_to_apply(|| {
                relaunched = true;
                Ok(())
            })
            .expect("restart goes ahead");

        assert!(relaunched);
    }

    #[test]
    fn a_failed_relaunch_is_reported() {
        let (_root, paths) = temp_paths();
        let installer = GadgetInstaller::new(paths, RegisteredGadgets::default());

        let error = installer
            .restart_to_apply(|| anyhow::bail!("exec failed"))
            .expect_err("relaunch failure surfaces");

        assert!(format!("{error:#}").contains("exec failed"));
    }

    // =========================================================
    // Failures name the gadget and the step
    // =========================================================

    /// Takes the write permission off a directory until it drops, so
    /// every rename into or out of it fails.
    #[cfg(unix)]
    struct ReadOnly(std::path::PathBuf);

    #[cfg(unix)]
    impl ReadOnly {
        fn new(dir: &Path) -> Self {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555))
                .expect("make the directory read-only");
            Self(dir.to_path_buf())
        }
    }

    #[cfg(unix)]
    impl Drop for ReadOnly {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755))
                .expect("make the directory writable again");
        }
    }

    /// Asserts that `error` starts with `prefix` and that an `io::Error`
    /// is among its sources.
    fn assert_io_failure_after(prefix: &str, error: anyhow::Error) {
        let chain = format!("{error:#}");
        assert!(
            chain.starts_with(prefix),
            "expected `{prefix}` first: {chain}"
        );
        assert!(
            crate::error::find_source::<std::io::Error>(error.as_ref()).is_some(),
            "no io::Error among the sources of {chain}"
        );
    }

    #[test]
    fn a_fresh_install_that_cannot_publish_names_the_gadget() {
        let (_root, paths) = temp_paths();
        let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
        std::fs::write(&paths.gadgets_dir, b"a file where the directory belongs")
            .expect("block the gadgets directory");

        let error = install(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            &archive,
        )
        .expect_err("the gadgets directory cannot be created");

        assert_io_failure_after(
            "install `weather`: create the user gadgets directory",
            error,
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_replace_that_cannot_publish_names_the_gadget() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
        let _locked = ReadOnly::new(&paths.gadgets_dir);

        let error = install(&paths, &registry, &mut PendingChanges::default(), &v2)
            .expect_err("the gadgets directory is read-only");

        assert_io_failure_after(
            "replace `weather` with the new version: keep the replaced archive as a backup",
            error,
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_undo_that_cannot_restore_the_backup_names_the_gadget() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let mut pending = PendingChanges::default();
        let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
        install(&paths, &registry, &mut pending, &v2).expect("replace");
        let _locked = ReadOnly::new(&paths.gadgets_dir);

        let error = undo(&paths, &registry, &mut pending, "weather")
            .expect_err("the gadgets directory is read-only");

        assert_io_failure_after(
            "restore the backup of `weather`: restore the backed-up archive",
            error,
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_undo_that_cannot_remove_a_fresh_install_names_the_gadget() {
        let (_root, paths) = temp_paths();
        let registry = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_src, v1) = archive_with_manifest("weather", "1.0.0", "");
        install(&paths, &registry, &mut pending, &v1).expect("fresh install");
        let _locked = ReadOnly::new(&paths.gadgets_dir);

        let error = undo(&paths, &registry, &mut pending, "weather")
            .expect_err("the gadgets directory is read-only");

        assert_io_failure_after(
            "remove the archive of `weather`: remove the installed archive",
            error,
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_uninstall_that_cannot_remove_the_archive_names_the_gadget() {
        let (_root, paths) = temp_paths();
        let registry = registered_user_gadget(&paths, "weather", "1.0.0");
        let _locked = ReadOnly::new(&paths.gadgets_dir);

        let error = uninstall(&paths, &registry, &mut PendingChanges::default(), "weather")
            .expect_err("the gadgets directory is read-only");

        assert_io_failure_after(
            "uninstall `weather`: keep the gadget archive for undo",
            error,
        );
    }

    // =========================================================
    // A gadget that no longer loads
    // =========================================================

    /// The uninstall the banner of a failed load runs: an archive without a
    /// registration or a record may go.
    fn uninstall_unloaded_id(
        paths: &InstallPaths,
        registered: &RegisteredGadgets,
        pending: &mut PendingChanges,
        gadget_id: &str,
    ) -> anyhow::Result<UninstallResult> {
        uninstall_with(paths, registered, pending, gadget_id, true)
    }

    #[test]
    fn uninstalling_a_gadget_that_no_longer_loads_keeps_its_archive_as_the_backup_and_its_data_until_restart()
     {
        let (_root, paths) = temp_paths();
        let broken = unloaded_gadget(&paths, "weather");
        let mut pending = PendingChanges::default();

        let result = uninstall_unloaded_id(
            &paths,
            &RegisteredGadgets::default(),
            &mut pending,
            "weather",
        )
        .expect("the uninstall goes through");

        assert!(result.requires_restart);
        assert_eq!(
            dir_entries(&paths.gadgets_dir),
            vec![".weather.torchsnap.prev", ".weather.uninstall"]
        );
        assert_eq!(
            std::fs::read(paths.backup("weather")).expect("the backup"),
            broken
        );
        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Uninstalled)
        ));
        assert!(data_kept(&paths, "weather"), "data stays until the restart");

        let settings = crate::gadget_install::store::MemorySettings::with_keys(&[]);
        let cleaned =
            process_uninstall_markers(&paths, &settings).expect("the next start cleans up");

        assert_eq!(cleaned, vec!["weather".to_owned()]);
        assert!(!paths.home("weather").exists());
    }

    #[test]
    fn undoing_the_uninstall_of_a_gadget_that_no_longer_loads_restores_its_archive() {
        let (_root, paths) = temp_paths();
        let broken = unloaded_gadget(&paths, "weather");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

        let undone = undo(&paths, &registered, &mut pending, "weather")
            .expect("the undo restores the archive although it does not load");

        assert_eq!(undone.restored_version, None);
        assert!(!undone.requires_restart);
        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
        assert_eq!(
            std::fs::read(paths.archive("weather")).expect("restored archive"),
            broken
        );
        assert!(pending.get("weather").is_none());
        assert!(data_kept(&paths, "weather"));
    }

    #[test]
    fn a_second_uninstall_of_a_gadget_that_no_longer_loads_asks_for_a_restart() {
        let (_root, paths) = temp_paths();
        unloaded_gadget(&paths, "weather");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

        let error = uninstall_unloaded_id(&paths, &registered, &mut pending, "weather")
            .expect_err("a second uninstall is refused");

        assert!(format!("{error:#}").contains("already uninstalled"));
    }

    /// The archive path of the id `a/../../outside` is `<root>/outside.torchsnap`
    /// once `gadgets/a` and `gadgets/.a` exist, and so are its backup and
    /// directory paths: only the id check keeps them from being acted on.
    #[test]
    fn an_id_that_climbs_out_of_the_gadgets_directory_is_not_uninstalled() {
        let (root, paths) = temp_paths();
        std::fs::create_dir_all(paths.gadgets_dir.join("a")).expect("create gadgets/a");
        std::fs::create_dir_all(paths.gadgets_dir.join(".a")).expect("create gadgets/.a");
        std::fs::write(root.path().join("outside.torchsnap"), b"not a gadget")
            .expect("write the outside file");
        std::fs::create_dir_all(root.path().join("outside")).expect("create the outside dir");
        std::fs::write(root.path().join("outside").join("keep"), b"keep").expect("write inside");
        let before = dir_entries(root.path());

        let error = uninstall_unloaded_id(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            "a/../../outside",
        )
        .expect_err("the id is refused");

        assert!(format!("{error:#}").contains("unknown gadget id"));
        assert_eq!(dir_entries(root.path()), before);
        assert_eq!(
            std::fs::read(root.path().join("outside.torchsnap")).expect("file stays"),
            b"not a gadget"
        );
        assert_eq!(
            std::fs::read(root.path().join("outside").join("keep")).expect("dir stays"),
            b"keep"
        );
        assert_eq!(dir_entries(&paths.gadgets_dir), vec![".a", "a"]);
    }

    #[test]
    fn a_directory_named_like_an_archive_is_not_uninstalled() {
        let (_root, paths) = temp_paths();
        std::fs::create_dir_all(paths.archive("weather")).expect("create the directory");
        std::fs::write(paths.archive("weather").join("keep"), b"keep").expect("write inside");

        let error = uninstall_unloaded_id(
            &paths,
            &RegisteredGadgets::default(),
            &mut PendingChanges::default(),
            "weather",
        )
        .expect_err("a directory is no archive");

        assert!(format!("{error:#}").contains("unknown gadget id"));
        assert_eq!(
            std::fs::read(paths.archive("weather").join("keep")).expect("stays"),
            b"keep"
        );
    }

    #[test]
    fn undoing_an_install_over_a_gadget_that_no_longer_loads_restores_it() {
        let (_root, paths) = temp_paths();
        let broken = unloaded_gadget(&paths, "weather");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
        install(&paths, &registered, &mut pending, &archive).expect("install");

        let undone =
            undo(&paths, &registered, &mut pending, "weather").expect("the undo restores it");

        assert_eq!(undone.restored_version, None);
        assert!(!undone.requires_restart);
        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
        assert_eq!(
            std::fs::read(paths.archive("weather")).expect("restored archive"),
            broken
        );
        assert!(pending.get("weather").is_none());
        assert!(data_kept(&paths, "weather"));
    }

    #[test]
    fn an_install_over_a_gadget_that_no_longer_loads_can_be_uninstalled_and_that_undone() {
        let (_root, paths) = temp_paths();
        let broken = unloaded_gadget(&paths, "weather");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
        install(&paths, &registered, &mut pending, &archive).expect("install");

        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

        assert_eq!(
            dir_entries(&paths.gadgets_dir),
            vec![".weather.torchsnap.prev", ".weather.uninstall"]
        );
        assert_eq!(
            std::fs::read(paths.backup("weather")).expect("the backup"),
            broken
        );
        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Uninstalled)
        ));

        undo(&paths, &registered, &mut pending, "weather").expect("undo");

        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
        assert_eq!(
            std::fs::read(paths.archive("weather")).expect("restored archive"),
            broken
        );
        assert!(pending.get("weather").is_none());
        assert!(data_kept(&paths, "weather"));
    }

    #[test]
    fn undoing_a_reinstall_over_a_gadget_that_no_longer_loads_returns_to_uninstalled() {
        let (_root, paths) = temp_paths();
        let broken = unloaded_gadget(&paths, "weather");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
        install(&paths, &registered, &mut pending, &archive).expect("reinstall");
        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Reinstalled { .. })
        ));

        let undone = undo(&paths, &registered, &mut pending, "weather").expect("undo");

        assert!(undone.requires_restart);
        assert!(matches!(
            pending.get("weather"),
            Some(PendingChange::Uninstalled)
        ));
        assert_eq!(
            dir_entries(&paths.gadgets_dir),
            vec![".weather.torchsnap.prev", ".weather.uninstall"]
        );
        assert_eq!(
            std::fs::read(paths.backup("weather")).expect("the backup"),
            broken
        );
    }

    /// A symlinked archive is moved and removed as the link; what it points
    /// to is never touched, not by the uninstall, the undo or the cleanup
    /// at the next start.
    #[cfg(unix)]
    #[test]
    fn a_gadget_that_no_longer_loads_behind_a_symlink_leaves_its_target_alone() {
        let (root, paths) = temp_paths();
        let (_src, broken) = archive_with_manifest("weather", "nightly", "");
        let target = root.path().join("elsewhere.torchsnap");
        std::fs::copy(&broken, &target).expect("place the target");
        let target_bytes = std::fs::read(&target).expect("read the target");
        std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
        std::os::unix::fs::symlink(&target, paths.archive("weather")).expect("create the link");
        std::fs::create_dir_all(paths.home("weather")).expect("create gadget home");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let target_is_untouched = || {
            std::fs::read(&target).is_ok_and(|bytes| bytes == target_bytes)
                && std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_file())
        };

        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

        assert!(
            std::fs::symlink_metadata(paths.backup("weather"))
                .expect("the backup")
                .is_symlink(),
            "the link itself is the backup"
        );
        assert!(!paths.archive("weather").exists());
        assert!(target_is_untouched());

        undo(&paths, &registered, &mut pending, "weather").expect("undo");

        assert!(
            std::fs::symlink_metadata(paths.archive("weather"))
                .expect("the restored archive")
                .is_symlink()
        );
        assert!(target_is_untouched());

        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather")
            .expect("uninstall again");
        let settings = crate::gadget_install::store::MemorySettings::with_keys(&[]);
        process_uninstall_markers(&paths, &settings).expect("the next start cleans up");

        assert!(!paths.home("weather").exists());
        assert!(target_is_untouched());
    }

    // The link is made with the Unix call, so the test exists only where
    // that call does.
    #[cfg(unix)]
    #[test]
    fn an_install_over_a_symlinked_gadget_that_no_longer_loads_keeps_the_link_as_the_backup() {
        let (root, paths) = temp_paths();
        let (_src, broken) = archive_with_manifest("weather", "nightly", "");
        let target = root.path().join("elsewhere.torchsnap");
        std::fs::copy(&broken, &target).expect("place the target");
        let target_bytes = std::fs::read(&target).expect("read the target");
        std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
        std::os::unix::fs::symlink(&target, paths.archive("weather")).expect("create the link");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_new, archive) = archive_with_manifest("weather", "1.4.0", "");

        install(&paths, &registered, &mut pending, &archive).expect("install");

        assert!(
            std::fs::symlink_metadata(paths.backup("weather"))
                .expect("the backup")
                .is_symlink()
        );
        assert!(
            std::fs::symlink_metadata(paths.archive("weather"))
                .expect("the new archive")
                .is_file()
        );
        assert_eq!(std::fs::read(&target).expect("target"), target_bytes);

        undo(&paths, &registered, &mut pending, "weather").expect("undo");

        assert!(
            std::fs::symlink_metadata(paths.archive("weather"))
                .expect("the restored link")
                .is_symlink()
        );
        assert_eq!(std::fs::read(&target).expect("target"), target_bytes);
    }

    // =========================================================
    // Uninstalling a failed load by its archive path
    // =========================================================

    #[test]
    fn the_installer_uninstalls_a_failed_load_by_its_archive_path_and_names_it_by_its_id() {
        let (_root, paths) = temp_paths();
        unloaded_gadget(&paths, "weather");
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());

        let result = installer
            .uninstall_unloaded(&paths.archive("weather"))
            .expect("the uninstall goes through");

        assert!(result.requires_restart);
        assert_eq!(
            installer.pending_overview().get("weather"),
            Some(&PendingGadget {
                kind: pending::PendingKind::Uninstalled,
                name: "weather".to_owned(),
                description: String::new(),
                version: None,
                previous_version: None,
            })
        );
        assert!(paths.backup("weather").exists());
    }

    #[test]
    fn a_failed_load_whose_id_another_gadget_runs_under_is_not_uninstalled() {
        let (_root, paths) = temp_paths();
        // `foo.torchsnap` does not load, while `other.torchsnap` holds a
        // healthy gadget whose manifest id is `foo`.
        let registered = registered_user_gadget(&paths, "foo", "1.0.0");
        std::fs::remove_file(paths.archive("foo")).expect("move the healthy archive away");
        let (_src, broken) = archive_with_manifest("foo", "nightly", "");
        std::fs::copy(&broken, paths.archive("foo")).expect("place the broken archive");
        let installer = GadgetInstaller::new(paths.clone(), registered);

        let error = installer
            .uninstall_unloaded(&paths.archive("foo"))
            .expect_err("a loaded gadget owns the id");

        assert!(format!("{error:#}").contains("loaded"));
        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["foo.torchsnap"]);
        assert!(data_kept(&paths, "foo"));
        assert!(installer.pending_overview().is_empty());
    }

    #[test]
    fn a_failed_load_with_a_change_waiting_for_its_id_is_not_uninstalled_again() {
        let (_root, paths) = temp_paths();
        unloaded_gadget(&paths, "weather");
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
        installer
            .uninstall_unloaded(&paths.archive("weather"))
            .expect("uninstall");
        let before = dir_entries(&paths.gadgets_dir);

        let error = installer
            .uninstall_unloaded(&paths.archive("weather"))
            .expect_err("a change waits");

        assert!(format!("{error:#}").contains("waiting"));
        assert_eq!(dir_entries(&paths.gadgets_dir), before);
    }

    #[test]
    fn a_path_that_is_no_archive_of_the_gadgets_directory_is_not_uninstalled() {
        let (root, paths) = temp_paths();
        unloaded_gadget(&paths, "weather");
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
        let stray = root.path().join("weather.torchsnap");
        std::fs::write(&stray, b"elsewhere").expect("write the stray file");

        for path in [
            stray.clone(),
            paths.directory("weather"),
            paths.backup("weather"),
            paths.gadgets_dir.join("..").join("weather.torchsnap"),
        ] {
            let error = installer
                .uninstall_unloaded(&path)
                .expect_err("not an archive of the gadgets directory");
            assert!(
                format!("{error:#}").contains("gadgets directory"),
                "{path:?}: {error:#}"
            );
        }

        assert_eq!(std::fs::read(&stray).expect("stays"), b"elsewhere");
        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
        assert!(installer.pending_overview().is_empty());
    }

    #[test]
    fn a_failed_load_next_to_a_hand_placed_directory_of_its_id_is_not_uninstalled() {
        let (_root, paths) = temp_paths();
        unloaded_gadget(&paths, "weather");
        std::fs::create_dir_all(paths.directory("weather")).expect("create the directory form");
        std::fs::write(paths.directory("weather").join("keep"), b"keep").expect("write inside");
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());

        let error = installer
            .uninstall_unloaded(&paths.archive("weather"))
            .expect_err("the directory would be deleted for good");

        assert!(
            format!("{error:#}").contains(&paths.directory("weather").display().to_string()),
            "{error:#}"
        );
        assert_eq!(
            std::fs::read(paths.directory("weather").join("keep")).expect("stays"),
            b"keep"
        );
        assert!(paths.archive("weather").exists());
        assert!(installer.pending_overview().is_empty());
    }

    #[test]
    fn the_plain_uninstall_refuses_an_archive_that_nothing_registered() {
        let (_root, paths) = temp_paths();
        unloaded_gadget(&paths, "foo");
        let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());

        let error = installer
            .uninstall("foo")
            .expect_err("only the banner's entry takes such an archive");

        assert!(format!("{error:#}").contains("unknown gadget id `foo`"));
        assert_eq!(dir_entries(&paths.gadgets_dir), vec!["foo.torchsnap"]);
        assert!(installer.pending_overview().is_empty());
    }

    /// A link whose target is gone is still the entry that discovery and
    /// the removal see, so it is moved and restored like any archive.
    #[cfg(unix)]
    #[test]
    fn a_dangling_link_is_uninstalled_and_restored_as_the_link() {
        let (root, paths) = temp_paths();
        std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
        std::os::unix::fs::symlink(root.path().join("gone.torchsnap"), paths.archive("weather"))
            .expect("create the link");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();

        uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

        assert!(
            std::fs::symlink_metadata(paths.backup("weather"))
                .expect("the link is the backup")
                .is_symlink()
        );
        assert!(std::fs::symlink_metadata(paths.archive("weather")).is_err());
        assert!(paths.uninstall_marker("weather").exists());

        undo(&paths, &registered, &mut pending, "weather").expect("undo");

        assert!(
            std::fs::symlink_metadata(paths.archive("weather"))
                .expect("the link is back")
                .is_symlink()
        );
        assert!(std::fs::symlink_metadata(paths.backup("weather")).is_err());
        assert!(!paths.uninstall_marker("weather").exists());
    }

    #[cfg(unix)]
    #[test]
    fn an_install_over_a_dangling_link_keeps_the_link_as_the_backup() {
        let (root, paths) = temp_paths();
        std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
        std::os::unix::fs::symlink(root.path().join("gone.torchsnap"), paths.archive("weather"))
            .expect("create the link");
        let registered = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

        install(&paths, &registered, &mut pending, &archive).expect("install");

        assert!(
            std::fs::symlink_metadata(paths.backup("weather"))
                .expect("the link is the backup")
                .is_symlink()
        );
        assert!(
            std::fs::symlink_metadata(paths.archive("weather"))
                .expect("the new archive")
                .is_file()
        );

        undo(&paths, &registered, &mut pending, "weather").expect("undo");

        assert!(
            std::fs::symlink_metadata(paths.archive("weather"))
                .expect("the link is back")
                .is_symlink()
        );
    }
}
