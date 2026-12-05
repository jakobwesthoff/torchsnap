// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Filesystem steps of install and uninstall, and the startup
//! cleanup that finishes an uninstall.
//!
//! Every function here works on `InstallPaths` alone. Deciding
//! *whether* an operation is allowed happens before these are called.

use std::path::Path;

use anyhow::Context;

use super::paths::{BACKUP_SUFFIX, InstallPaths, UNINSTALL_MARKER_SUFFIX};
use super::store::strip_gadget_settings;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_host_api::frecency::FrecencyStore;
use torchsnap_settings::store::SettingsStore;

/// Whether `path` is an entry on disk, a link whose target is gone
/// included. Discovery and every move or removal here act on the entry
/// itself, so a dangling link is as present as a file.
fn is_entry(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Whether a backup of `gadget_id` is waiting to be restored.
pub fn has_backup(paths: &InstallPaths, gadget_id: &GadgetId) -> bool {
    is_entry(&paths.backup(gadget_id))
}

/// Place `source` at `gadgets/<id>.torchsnap`.
///
/// The copy goes to a dot-prefixed temp file in the same directory
/// first and is then renamed into place. Rename within one filesystem
/// is atomic, so a crash mid-copy leaves only the temp file, which
/// startup discovery skips because it is not a plain `*.torchsnap`
/// entry.
pub fn publish_fresh(
    paths: &InstallPaths,
    source: &Path,
    gadget_id: &GadgetId,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(&paths.gadgets_dir).context("create the user gadgets directory")?;

    let tmp_path = paths
        .gadgets_dir
        .join(format!(".{gadget_id}.torchsnap.tmp"));
    std::fs::copy(source, &tmp_path).context("copy the archive into its staging location")?;
    std::fs::rename(&tmp_path, paths.archive(gadget_id))
        .context("move the staged archive into place")?;
    Ok(())
}

/// Swap the archive at `gadgets/<id>.torchsnap` for `source`, keeping
/// the current one as `.<id>.torchsnap.prev` for undo.
///
/// The backup is written only if none exists yet, so it always holds
/// what was on disk before the first replace of this session: the
/// version that runs until restart, or the first pending install. The
/// current archive is renamed rather than copied, which keeps its
/// inode, so a running gadget holding it open keeps reading the same
/// bytes.
pub fn publish_replace(
    paths: &InstallPaths,
    source: &Path,
    gadget_id: &GadgetId,
) -> anyhow::Result<()> {
    let archive = paths.archive(gadget_id);
    let backup = paths.backup(gadget_id);
    let backed_up = !is_entry(&backup) && is_entry(&archive);
    if backed_up {
        std::fs::rename(&archive, &backup).context("keep the replaced archive as a backup")?;
    }
    let published = publish_fresh(paths, source, gadget_id);
    if published.is_err() && backed_up {
        // Without this the gadget would have no archive until an undo.
        // A stop before this line is covered by `remove_stale_backups`.
        std::fs::rename(&backup, &archive).context("put the replaced archive back")?;
    }
    published
}

/// Put `.<id>.torchsnap.prev` back as `<id>.torchsnap`. Returns
/// false when there is no backup to restore.
pub fn restore_backup(paths: &InstallPaths, gadget_id: &GadgetId) -> anyhow::Result<bool> {
    let backup = paths.backup(gadget_id);
    if !is_entry(&backup) {
        return Ok(false);
    }
    std::fs::rename(&backup, paths.archive(gadget_id)).context("restore the backed-up archive")?;
    Ok(true)
}

/// Delete `<id>.torchsnap` if it exists.
pub fn remove_archive(paths: &InstallPaths, gadget_id: &GadgetId) -> anyhow::Result<()> {
    let archive = paths.archive(gadget_id);
    if is_entry(&archive) {
        std::fs::remove_file(&archive).context("remove the installed archive")?;
    }
    Ok(())
}

/// Delete the uninstall marker if it exists, cancelling the cleanup
/// the next startup would do.
pub fn remove_marker(paths: &InstallPaths, gadget_id: &GadgetId) -> anyhow::Result<()> {
    let marker = paths.uninstall_marker(gadget_id);
    if marker.exists() {
        std::fs::remove_file(&marker).context("remove the uninstall marker")?;
    }
    Ok(())
}

/// What `remove_user_gadget` found on disk.
#[derive(Debug, PartialEq, Eq)]
pub struct Removal {
    pub archive_removed: bool,
    pub directory_removed: bool,
}

/// Take a user gadget off disk.
///
/// For a gadget whose archive was on disk at startup (`registered`,
/// whether it loaded or not), that archive is kept as
/// `.<id>.torchsnap.prev` so the uninstall can be undone until restart:
/// if a replace already put it there, the newer archive is simply
/// deleted. An uninstall marker then tells the next
/// startup to delete the gadget's data and settings; the gadget keeps
/// running until restart, and deleting them now would pull data out
/// from under the live instance, which can write it back. A gadget that
/// only existed as an install of this session has no data yet, so its
/// archive and any backup are deleted outright and no marker is needed.
///
/// A hand-placed directory form is deleted in either case and cannot
/// be restored by undo.
pub fn remove_user_gadget(
    paths: &InstallPaths,
    gadget_id: &GadgetId,
    registered: bool,
) -> anyhow::Result<Removal> {
    let archive = paths.archive(gadget_id);
    let backup = paths.backup(gadget_id);
    let archive_removed = is_entry(&archive);
    if archive_removed {
        if registered && !is_entry(&backup) {
            std::fs::rename(&archive, &backup).context("keep the gadget archive for undo")?;
        } else {
            std::fs::remove_file(&archive).context("remove the gadget archive")?;
        }
    }
    if !registered && is_entry(&backup) {
        std::fs::remove_file(&backup).context("remove the replaced archive's backup")?;
    }

    let directory = paths.directory(gadget_id);
    let directory_removed = directory.exists();
    if directory_removed {
        std::fs::remove_dir_all(&directory).context("remove the gadget directory")?;
    }

    if registered {
        std::fs::create_dir_all(&paths.gadgets_dir).context("create the user gadgets directory")?;
        std::fs::write(paths.uninstall_marker(gadget_id), b"")
            .context("write the uninstall marker")?;
    }

    Ok(Removal {
        archive_removed,
        directory_removed,
    })
}

/// Remember that the next start should open Settings on the Gadgets
/// section, so a user who restarted to apply gadget changes sees them.
pub fn write_reopen_marker(paths: &InstallPaths) -> anyhow::Result<()> {
    if let Some(parent) = paths.reopen_settings_marker.parent() {
        std::fs::create_dir_all(parent).context("create the app data directory")?;
    }
    std::fs::write(&paths.reopen_settings_marker, b"").context("write the reopen marker")
}

/// Consume the reopen marker. True when it was there.
pub fn take_reopen_marker(paths: &InstallPaths) -> anyhow::Result<bool> {
    match std::fs::remove_file(&paths.reopen_settings_marker) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).context("remove the reopen marker"),
    }
}

/// Settle the backups the previous session left: delete each one, or
/// put it back as the archive when it is all the gadget has left.
///
/// Undo only works until restart, and after a restart the archive on
/// disk is the one that runs, so a backup beside an archive is stale.
/// A backup with neither an archive nor an uninstall marker is what a
/// stop between the backup rename and the step after it leaves: the
/// replace or uninstall never took effect, and deleting the backup
/// would lose the gadget. Run this after [`process_uninstall_markers`],
/// which deletes the backups of the uninstalls it finishes.
pub fn remove_stale_backups(paths: &InstallPaths) -> anyhow::Result<()> {
    let entries = match std::fs::read_dir(&paths.gadgets_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).context("read the user gadgets directory"),
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        let file_name = entry.file_name();
        let Some(backed_up) = file_name
            .to_str()
            .and_then(|name| name.strip_prefix('.')?.strip_suffix(BACKUP_SUFFIX))
        else {
            continue;
        };
        // A backup whose name is no gadget id is stale, whatever it holds.
        let restorable = GadgetId::new(backed_up).ok().filter(|gadget_id| {
            !is_entry(&paths.archive(gadget_id)) && !is_entry(&paths.uninstall_marker(gadget_id))
        });
        if let Some(gadget_id) = restorable {
            std::fs::rename(entry.path(), paths.archive(&gadget_id))
                .context("restore the archive an interrupted change left as a backup")?;
        } else {
            std::fs::remove_file(entry.path()).context("remove a stale replace backup")?;
        }
    }
    Ok(())
}

/// Finish every uninstall from the previous session: delete the
/// gadget's state tree, settings and usage history, then its marker.
/// Returns the ids that were cleaned up.
///
/// Runs in `setup` before settings are initialized and before gadgets
/// load, so nothing is running for these ids yet. A marker is removed
/// only after its cleanup succeeded, so a failure is retried on the
/// next start. `remove_dir_all` removes a symlink itself rather than
/// following it (std behaviour since Rust 1.58.1), so a link planted
/// inside `gadget-home/<id>/` cannot redirect the deletion elsewhere.
pub fn process_uninstall_markers(
    paths: &InstallPaths,
    settings: &dyn SettingsStore,
) -> anyhow::Result<Vec<GadgetId>> {
    let entries = match std::fs::read_dir(&paths.gadgets_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).context("read the user gadgets directory"),
    };

    // Marker names turn into paths under `gadget-home/`, so only names
    // that are valid gadget ids (lowercase, digits, hyphens) are acted
    // on. Anything else, `..` included, is ignored.
    let mut gadget_ids: Vec<GadgetId> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name
                .strip_prefix('.')?
                .strip_suffix(UNINSTALL_MARKER_SUFFIX)?;
            GadgetId::new(id).ok()
        })
        .collect();
    gadget_ids.sort();

    for gadget_id in &gadget_ids {
        let home = paths.home(gadget_id);
        if home.exists() {
            std::fs::remove_dir_all(&home)
                .with_context(|| format!("remove the gadget-home directory of `{gadget_id}`"))?;
        }
        strip_gadget_settings(settings, gadget_id)?;
        // A gadget of the same id installed later reads its own usage
        // history, so the old one goes with the gadget.
        FrecencyStore::forget_gadget(&paths.app_data_dir, gadget_id)
            .with_context(|| format!("delete the usage history of `{gadget_id}`"))?;
        // The backup of an uninstalled gadget goes before its marker, so
        // the backup sweep that follows finds no backup it would restore.
        let backup = paths.backup(gadget_id);
        if is_entry(&backup) {
            std::fs::remove_file(&backup)
                .with_context(|| format!("remove the kept archive of `{gadget_id}`"))?;
        }
        std::fs::remove_file(paths.uninstall_marker(gadget_id))
            .with_context(|| format!("remove the uninstall marker of `{gadget_id}`"))?;
    }

    Ok(gadget_ids)
}

#[cfg(test)]
#[path = "archive_ops_tests.rs"]
mod tests;
