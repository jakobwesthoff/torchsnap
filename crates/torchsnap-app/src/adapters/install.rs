// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InstallPort` over core's install queue and `GadgetInstaller`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use futures::stream::BoxStream;
use torchsnap_base::app_dirs::OwnDir;
use torchsnap_base::paths::PlatformPaths;
use torchsnap_base::settings::SettingsStore;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_install::provenance::{Provenance, ProvenanceSource};
use torchsnap_install::{
    GadgetInstaller, InstallOrigin, InstallPaths, InstallQueue, InstallRequestId,
    InstallRequestView, PendingGadget, QueueContext, RegisteredGadgets, StagingArea,
    delete_native_clipboard_history, move_renamed_gadgets, process_in_background,
    process_uninstall_markers, submit_inputs, take_reopen_marker,
};

use torchsnap_platform::{DownloadOrigin, Downloads};

use crate::bridge::pump;
use crate::ports::PortError;
use crate::ports::install::{InstallChange, InstallPort};

/// Where staged copies of picked archives go, below the app's cache
/// directory.
const STAGING_DIR: &str = "install-staging";

/// Starts the app again once this process has exited. Blocks.
pub type Relaunch = Arc<dyn Fn() -> anyhow::Result<()> + Send + Sync>;

pub struct CoreInstall {
    installer: Arc<GadgetInstaller>,
    queue: Arc<InstallQueue>,
    relaunch: Relaunch,
}

impl CoreInstall {
    /// Starts the install queue over the gadgets registered at start, and
    /// queues what arrived before. `platform` resolves a gadget's command
    /// rules as loading would, and `own_dirs` are the directories they may
    /// not point into, so a review refuses rules loading refuses.
    /// `provenance` says where a picked archive was downloaded from.
    /// `relaunch` is what "Restart now" runs after leaving its marker.
    pub fn start(
        app_data_dir: &Path,
        app_cache_dir: &Path,
        registered: RegisteredGadgets,
        platform: Option<Arc<PlatformPaths>>,
        own_dirs: Vec<OwnDir>,
        provenance: Arc<dyn ProvenanceSource>,
        relaunch: Relaunch,
    ) -> Self {
        let installer =
            GadgetInstaller::new(InstallPaths::new(app_data_dir, app_cache_dir), registered);
        let queue = Arc::new(InstallQueue::new());
        let staging = StagingArea::new(app_cache_dir.join(STAGING_DIR));
        let buffered = queue.start(QueueContext {
            installer: Arc::clone(&installer),
            staging,
            platform,
            own_dirs,
            provenance,
        });
        process_in_background(&queue, buffered);
        Self {
            installer,
            queue,
            relaunch,
        }
    }
}

/// Where a picked archive was downloaded from, as the platform's
/// [`Downloads`] recorded it.
pub struct PlatformProvenance {
    downloads: Arc<dyn Downloads>,
}

impl PlatformProvenance {
    pub fn new(downloads: Arc<dyn Downloads>) -> Self {
        Self { downloads }
    }
}

impl ProvenanceSource for PlatformProvenance {
    /// A platform that cannot say counts as knowing nothing, so the
    /// review shows no provenance line.
    fn provenance(&self, archive: &Path) -> Option<Provenance> {
        let DownloadOrigin {
            download_url,
            referrer_url,
            downloaded_by,
        } = self.downloads.origin(archive).unwrap_or_else(|error| {
            log::debug!(path:% = archive.display(), reason:% = error; "Could not read where {} came from: {error}", archive.display());
            None
        })?;
        Some(Provenance {
            download_url,
            referrer_url,
            downloaded_by,
        })
    }
}

/// What the start-up steps found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Startup {
    /// "Restart now" of the last session left its marker: Settings
    /// opens on the Gadgets page.
    pub reopen_settings: bool,
}

/// The install steps that run before the gadget host starts (the
/// `install_startup` step): finishes the uninstalls of the last session,
/// moves the state of the renamed gadgets to their new ids, deletes the old
/// clipboard history, takes the reopen marker and clears the staging
/// directory.
/// Nothing runs yet that could hold what these remove or move.
///
/// A step that fails is logged and the next one still runs: a gadget
/// directory that cannot be read must not keep Settings from reopening.
/// An uninstall marker survives its own failure and is retried at the
/// next start.
pub fn run_startup(
    app_data_dir: &Path,
    app_cache_dir: &Path,
    settings: &dyn SettingsStore,
) -> Startup {
    let paths = InstallPaths::new(app_data_dir, app_cache_dir);
    match process_uninstall_markers(&paths, settings) {
        Ok(removed) if !removed.is_empty() => {
            log::info!(gadgets = removed.join(", ").as_str(); "Removed the files of the uninstalled gadgets {}", removed.join(", "));
        }
        Ok(_) => {}
        Err(error) => {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not finish an uninstall: {error:#}")
        }
    }
    match move_renamed_gadgets(&paths, settings) {
        Ok(moved) if !moved.is_empty() => {
            let moved: Vec<&str> = moved.iter().map(GadgetId::as_str).collect();
            log::info!(
                gadgets = moved.join(", ").as_str(); "Moved the data of the renamed gadgets {} to their new ids",
                moved.join(", ")
            );
        }
        Ok(_) => {}
        Err(error) => {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not move the data of a renamed gadget: {error:#}")
        }
    }
    // After the move, which brings a history under an old id to the new one.
    match delete_native_clipboard_history(&paths) {
        Ok(true) => log::info!(
            reason = "the Clipboard gadget keeps its own";
            "Deleted the clipboard history of earlier versions: the Clipboard gadget now keeps its own"
        ),
        Ok(false) => {}
        Err(error) => {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not delete the clipboard history of earlier versions: {error:#}")
        }
    }
    let reopen_settings = take_reopen_marker(&paths).unwrap_or_else(|error| {
        log::warn!(reason:% = format_args!("{error:#}"); "Could not read the note that Settings opens again: {error:#}");
        false
    });
    if let Err(error) = StagingArea::new(app_cache_dir.join(STAGING_DIR)).sweep() {
        log::warn!(reason:% = format_args!("{error:#}"); "Could not clear the install staging directory: {error:#}");
    }
    Startup { reopen_settings }
}

impl InstallPort for CoreInstall {
    fn queue(&self) -> Vec<InstallRequestView> {
        self.queue.snapshot()
    }

    fn pending(&self) -> HashMap<GadgetId, PendingGadget> {
        self.installer.pending_overview()
    }

    fn changes(&self) -> BoxStream<'static, InstallChange> {
        let queue = pump::watch_stream(self.queue.subscribe()).map(InstallChange::Queue);
        let pending =
            pump::watch_stream(self.installer.subscribe_pending()).map(InstallChange::Pending);
        futures::stream::select(queue, pending).boxed()
    }

    fn uninstall(&self, id: &GadgetId) -> Result<(), PortError> {
        self.installer
            .uninstall(id)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The gadget was not uninstalled", error))
    }

    fn unloaded_gadget_id(&self, path: &Path) -> Option<GadgetId> {
        self.installer.paths().unloaded_archive_id(path)
    }

    fn uninstall_unloaded(&self, path: &Path) -> Result<(), PortError> {
        self.installer
            .uninstall_unloaded(path)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The gadget was not uninstalled", error))
    }

    fn submit(&self, paths: &[PathBuf], origin: InstallOrigin) {
        // The paths are absolute, so the working directory plays no part.
        let submission = submit_inputs(&self.queue, paths, Path::new("/"), origin);
        process_in_background(&self.queue, submission.queued);
    }

    fn confirm(&self, id: &InstallRequestId) -> Result<(), PortError> {
        self.queue
            .confirm(id)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The gadget was not installed", error))
    }

    fn dismiss(&self, id: &InstallRequestId) -> Result<(), PortError> {
        self.queue
            .dismiss(id)
            .map_err(|error| PortError::caused_by("The request was not dismissed", error))
    }

    fn restart_to_apply(&self) -> Result<(), PortError> {
        self.installer
            .restart_to_apply(|| (self.relaunch)())
            .map_err(|error| PortError::caused_by("Torchsnap did not restart", error))
    }
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
