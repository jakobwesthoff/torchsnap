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

use torchsnap_gadget_manifest::validate_gadget_id;
use torchsnap_gadget_source::source::{ArchiveSource, GadgetSource};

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
        registered.bundled_ids(),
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
            restored_version(paths, registered, gadget_id)
        }
        // A backup here is the first install of this session, replaced
        // since; without one the install was the only one and goes.
        PendingChange::Installed { .. } => {
            if archive_ops::has_backup(paths, gadget_id) {
                // The record needs the manifest of the archive that comes
                // back. Reading it from the backup first means an unreadable
                // one fails the undo before any file has moved.
                let manifest = manifest_of_archive(&paths.backup(gadget_id))
                    .with_context(|| format!("read the manifest of the backup of `{gadget_id}`"))?;
                archive_ops::restore_backup(paths, gadget_id)
                    .with_context(|| format!("restore the backup of `{gadget_id}`"))?;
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
            restored_version(paths, registered, gadget_id)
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

/// The version of the archive that an undo put back. It is information
/// for the caller only: the files are back when this runs, so a manifest
/// that cannot be read is logged and answers `None` instead of failing an
/// undo that has happened. An archive that did not load at startup is not
/// read: its manifest is why it did not load.
fn restored_version(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    gadget_id: &str,
) -> Option<String> {
    registered.get(gadget_id)?;
    match manifest_of_archive(&paths.archive(gadget_id)) {
        Ok(manifest) => Some(manifest.gadget.version),
        Err(e) => {
            log::warn!("failed to read the version of the restored `{gadget_id}`: {e:#}");
            None
        }
    }
}

fn manifest_of_archive(archive: &Path) -> anyhow::Result<torchsnap_gadget_manifest::Manifest> {
    Ok(ArchiveSource::open(archive)
        .context("read the archive")?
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
    // The marker of an uninstall deletes the data of the id. An archive
    // under a bundled id that nothing registered is not that gadget's,
    // and the data is.
    if registration.is_none() && registered.bundled_ids().iter().any(|id| id == gadget_id) {
        anyhow::bail!(
            "the id `{gadget_id}` is reserved for the gadget of that id that ships with Torchsnap; remove the file by hand"
        );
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
mod tests;
