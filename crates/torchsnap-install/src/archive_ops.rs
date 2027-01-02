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

use super::paths::{InstallPaths, UNINSTALL_MARKER_SUFFIX, UNINSTALL_UNFINISHED};
use super::store::strip_gadget_settings;
use torchsnap_base::settings::store::SettingsStore;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;

/// Whether `path` is an entry on disk, a link whose target is gone
/// included. Discovery and every move or removal here act on the entry
/// itself, so a dangling link is as present as a file.
fn is_entry(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Place `source` at `gadgets/<id>.torchsnap`, over the archive that is
/// there, if any.
///
/// The copy goes to a dot-prefixed temp file in the same directory
/// first and is then renamed into place. Rename within one filesystem
/// is atomic, so a crash mid-copy leaves only the temp file, which
/// startup discovery skips because it is not a plain `*.torchsnap`
/// entry. The rename unlinks the old archive instead of writing into it,
/// so a running gadget that holds it open keeps reading the same bytes.
pub fn publish(paths: &InstallPaths, source: &Path, gadget_id: &GadgetId) -> anyhow::Result<()> {
    std::fs::create_dir_all(&paths.gadgets_dir).context("create the user gadgets directory")?;

    let tmp_path = paths
        .gadgets_dir
        .join(format!(".{gadget_id}.torchsnap.tmp"));
    std::fs::copy(source, &tmp_path).context("copy the archive into its staging location")?;
    std::fs::rename(&tmp_path, paths.archive(gadget_id))
        .context("move the staged archive into place")?;

    // An uninstall that failed half way left its marker unfinished. The
    // archive published now is the gadget's, so the marker only has to
    // delete the old data.
    let marker = paths.uninstall_marker(gadget_id);
    if std::fs::read(&marker).is_ok_and(|held| held == UNINSTALL_UNFINISHED) {
        std::fs::write(&marker, b"").context("finish the uninstall marker")?;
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
/// whether it loaded or not), an uninstall marker tells the next startup
/// to delete the gadget's data and settings. The gadget keeps running
/// until restart, and deleting them now would pull data out from under
/// the live instance, which can write it back. A gadget that only
/// existed as an install of this session has no data yet, so its archive
/// is deleted and no marker is needed.
///
/// The marker is written first and marked unfinished, the files go next,
/// and the marker is emptied last. A stop in between leaves a marker that
/// tells the next startup to remove what is still there
/// ([`process_uninstall_markers`]), so no stop leaves a gadget that loads
/// on emptied data or data that nothing deletes. The archive is removed,
/// not moved: a running gadget keeps reading the open file, and the entry
/// is gone for the next start's discovery.
pub fn remove_user_gadget(
    paths: &InstallPaths,
    gadget_id: &GadgetId,
    registered: bool,
) -> anyhow::Result<Removal> {
    let marker = paths.uninstall_marker(gadget_id);
    if registered {
        std::fs::create_dir_all(&paths.gadgets_dir).context("create the user gadgets directory")?;
        std::fs::write(&marker, UNINSTALL_UNFINISHED).context("write the uninstall marker")?;
    }

    let archive = paths.archive(gadget_id);
    let archive_removed = is_entry(&archive);
    if archive_removed {
        std::fs::remove_file(&archive).context("remove the gadget archive")?;
    }

    let directory = paths.directory(gadget_id);
    let directory_removed = directory.exists();
    if directory_removed {
        std::fs::remove_dir_all(&directory).context("remove the gadget directory")?;
    }

    if registered {
        std::fs::write(&marker, b"").context("finish the uninstall marker")?;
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

/// Finish every uninstall from the previous session: delete the
/// gadget's state tree, compiled code, cached icons, settings and usage
/// history, then its marker.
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
        // An unfinished marker comes from an uninstall that a stop cut
        // short, so the files it should have removed go first.
        let marker = paths.uninstall_marker(gadget_id);
        if std::fs::read(&marker).is_ok_and(|held| held == UNINSTALL_UNFINISHED) {
            let archive = paths.archive(gadget_id);
            if is_entry(&archive) {
                std::fs::remove_file(&archive)
                    .with_context(|| format!("remove the archive of `{gadget_id}`"))?;
            }
            let directory = paths.directory(gadget_id);
            if directory.exists() {
                std::fs::remove_dir_all(&directory)
                    .with_context(|| format!("remove the directory of `{gadget_id}`"))?;
            }
        }
        let home = paths.home(gadget_id);
        if home.exists() {
            std::fs::remove_dir_all(&home)
                .with_context(|| format!("remove the gadget-home directory of `{gadget_id}`"))?;
        }
        let compiled = paths.compile_cache(gadget_id);
        if compiled.exists() {
            std::fs::remove_dir_all(&compiled)
                .with_context(|| format!("remove the compiled code of `{gadget_id}`"))?;
        }
        let icons = paths.icon_cache(gadget_id);
        if icons.exists() {
            std::fs::remove_dir_all(&icons)
                .with_context(|| format!("remove the cached icons of `{gadget_id}`"))?;
        }
        strip_gadget_settings(settings, gadget_id)?;
        // A gadget of the same id installed later reads its own usage
        // history, so the old one goes with the gadget.
        FrecencyStore::forget_gadget(&paths.app_data_dir, gadget_id)
            .with_context(|| format!("delete the usage history of `{gadget_id}`"))?;
        std::fs::remove_file(paths.uninstall_marker(gadget_id))
            .with_context(|| format!("remove the uninstall marker of `{gadget_id}`"))?;
    }

    Ok(gadget_ids)
}

#[cfg(test)]
#[path = "archive_ops_tests.rs"]
mod tests;
