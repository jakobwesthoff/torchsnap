// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InstallPort` over core's install queue and `GadgetInstaller`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use futures::stream::BoxStream;
use torchsnap_core::gadget_install::{
    GadgetInstaller, InstallOrigin, InstallPaths, InstallQueue, InstallRequestView, PendingGadget,
    QueueContext, RegisteredGadgets, StagingArea, process_in_background, process_uninstall_markers,
    remove_stale_backups, submit_inputs, take_reopen_marker,
};
use torchsnap_core::paths::PlatformPaths;
use torchsnap_core::settings::SettingsStore;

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
    /// rules as loading would, so a review refuses rules loading refuses.
    /// `relaunch` is what "Restart now" runs after leaving its marker.
    pub fn start(
        app_data_dir: &Path,
        app_cache_dir: &Path,
        registered: RegisteredGadgets,
        platform: Option<Arc<PlatformPaths>>,
        relaunch: Relaunch,
    ) -> Self {
        let installer = GadgetInstaller::new(InstallPaths::new(app_data_dir), registered);
        let queue = Arc::new(InstallQueue::new());
        let staging = StagingArea::new(app_cache_dir.join(STAGING_DIR));
        let buffered = queue.start(QueueContext {
            installer: Arc::clone(&installer),
            staging,
            platform,
        });
        process_in_background(&queue, buffered);
        Self {
            installer,
            queue,
            relaunch,
        }
    }
}

/// What the start-up steps found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Startup {
    /// "Restart now" of the last session left its marker: Settings
    /// opens on the Gadgets page.
    pub reopen_settings: bool,
}

/// The install steps that run before the gadget host starts (start
/// step 12): finishes the uninstalls of the last session, takes the
/// reopen marker, deletes the replace backups and clears the staging
/// directory. Nothing runs yet that could hold what these remove.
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
    let paths = InstallPaths::new(app_data_dir);
    match process_uninstall_markers(&paths, settings) {
        Ok(removed) if !removed.is_empty() => {
            log::info!("finished the uninstall of {}", removed.join(", "));
        }
        Ok(_) => {}
        Err(error) => log::warn!("failed to finish an uninstall: {error:#}"),
    }
    let reopen_settings = take_reopen_marker(&paths).unwrap_or_else(|error| {
        log::warn!("failed to take the reopen marker: {error:#}");
        false
    });
    if let Err(error) = remove_stale_backups(&paths) {
        log::warn!("failed to delete the replace backups: {error:#}");
    }
    if let Err(error) = StagingArea::new(app_cache_dir.join(STAGING_DIR)).sweep() {
        log::warn!("failed to clear the install staging directory: {error:#}");
    }
    Startup { reopen_settings }
}

impl InstallPort for CoreInstall {
    fn queue(&self) -> Vec<InstallRequestView> {
        self.queue.snapshot()
    }

    fn pending(&self) -> HashMap<String, PendingGadget> {
        self.installer.pending_overview()
    }

    fn changes(&self) -> BoxStream<'static, InstallChange> {
        let queue = pump::watch_stream(self.queue.subscribe()).map(InstallChange::Queue);
        let pending =
            pump::watch_stream(self.installer.subscribe_pending()).map(InstallChange::Pending);
        futures::stream::select(queue, pending).boxed()
    }

    fn uninstall(&self, id: &str) -> Result<(), PortError> {
        self.installer
            .uninstall(id)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The gadget was not uninstalled", error))
    }

    fn unloaded_gadget_id(&self, path: &Path) -> Option<String> {
        self.installer.paths().unloaded_archive_id(path)
    }

    fn uninstall_unloaded(&self, path: &Path) -> Result<(), PortError> {
        self.installer
            .uninstall_unloaded(path)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The gadget was not uninstalled", error))
    }

    fn undo(&self, id: &str) -> Result<(), PortError> {
        self.installer
            .undo(id)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The change was not undone", error))
    }

    fn submit(&self, paths: &[PathBuf], origin: InstallOrigin) {
        // The paths are absolute, so the working directory plays no part.
        let submission = submit_inputs(&self.queue, paths, Path::new("/"), origin);
        process_in_background(&self.queue, submission.queued);
    }

    fn confirm(&self, id: &str) -> Result<(), PortError> {
        self.queue
            .confirm(id)
            .map(|_| ())
            .map_err(|error| PortError::caused_by("The gadget was not installed", error))
    }

    fn dismiss(&self, id: &str) -> Result<(), PortError> {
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
mod tests {
    use std::time::Duration;

    use std::path::PathBuf;

    use torchsnap_core::gadget_install::InstallOrigin;
    use torchsnap_core::gadget_install::pending::PendingKind;
    use torchsnap_core::gadget_install::queue::RequestStateView;
    use torchsnap_core::gadget_install::registered::Registration;
    use torchsnap_core::settings::SettingsStore;
    use torchsnap_core::wasm::manifest::Manifest;
    use torchsnap_core::wasm::manifest::test_helpers::archive_with_manifest;

    use super::*;

    fn weather() -> Manifest {
        Manifest::parse(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            "#,
        )
        .expect("the manifest parses")
    }

    /// An install state with a user gadget `weather` registered, in a
    /// temporary data directory.
    fn started() -> (CoreInstall, tempfile::TempDir) {
        started_with(Arc::new(|| Ok(())))
    }

    fn started_with(relaunch: Relaunch) -> (CoreInstall, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("data");
        let paths = InstallPaths::new(&data);
        std::fs::create_dir_all(&paths.gadgets_dir).expect("gadgets dir");
        let (_built, archive) = archive_with_manifest("weather", "1.0.0", "");
        std::fs::copy(archive, paths.archive("weather")).expect("the archive is in place");
        let registered = RegisteredGadgets::from_entries([(
            "weather".to_owned(),
            Registration::User {
                manifest: Box::new(weather()),
                is_directory: false,
            },
        )]);
        let install =
            CoreInstall::start(&data, &dir.path().join("cache"), registered, None, relaunch);
        (install, dir)
    }

    #[test]
    fn nothing_is_queued_or_pending_at_the_start() {
        let (install, _dir) = started();
        assert!(install.queue().is_empty());
        assert!(install.pending().is_empty());
    }

    #[test]
    fn an_uninstall_leaves_a_pending_change_that_undo_takes_back() {
        let (install, _dir) = started();

        install.uninstall("weather").expect("uninstalls");
        assert_eq!(
            install.pending().get("weather").map(|gadget| gadget.kind),
            Some(PendingKind::Uninstalled)
        );

        install.undo("weather").expect("undoes");
        assert!(install.pending().is_empty());
    }

    #[test]
    fn a_failed_load_is_uninstalled_by_its_archive_path_and_the_undo_restores_it() {
        let (install, dir) = started();
        let paths = InstallPaths::new(&dir.path().join("data"));
        let (_built, broken) = archive_with_manifest("tides", "nightly", "");
        std::fs::copy(&broken, paths.archive("tides")).expect("the broken archive is in place");
        let path = paths.archive("tides");

        assert_eq!(install.unloaded_gadget_id(&path), Some("tides".to_owned()));
        install.uninstall_unloaded(&path).expect("uninstalls");
        assert_eq!(
            install.pending().get("tides").map(|gadget| gadget.kind),
            Some(PendingKind::Uninstalled)
        );
        assert!(!path.exists());

        install.undo("tides").expect("undoes");
        assert!(install.pending().is_empty());
        assert!(path.exists());
    }

    #[test]
    fn the_archive_of_a_loaded_gadget_is_not_uninstalled_as_a_failed_load() {
        let (install, dir) = started();
        let path = InstallPaths::new(&dir.path().join("data")).archive("weather");

        let error = install.uninstall_unloaded(&path).expect_err("refused");

        assert_eq!(error.message, "The gadget was not uninstalled");
        assert!(path.exists());
        assert!(install.pending().is_empty());
    }

    #[test]
    fn a_path_outside_the_gadgets_directory_has_no_id() {
        let (install, dir) = started();

        assert_eq!(
            install.unloaded_gadget_id(&dir.path().join("weather.torchsnap")),
            None
        );
    }

    #[test]
    fn a_refused_uninstall_carries_the_reason_as_detail() {
        let (install, _dir) = started();

        let error = install.uninstall("clipboard-manager").expect_err("refused");

        assert_eq!(error.message, "The gadget was not uninstalled");
        assert!(error.detail().is_some_and(|detail| !detail.is_empty()));
    }

    #[test]
    fn undoing_a_gadget_without_a_change_is_refused() {
        let (install, _dir) = started();
        let error = install.undo("weather").expect_err("nothing to undo");
        assert_eq!(error.message, "The change was not undone");
    }

    /// The next change of `changes`, within five seconds.
    fn next(
        runtime: &tokio::runtime::Runtime,
        changes: &mut BoxStream<'static, InstallChange>,
    ) -> Option<InstallChange> {
        runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(5), changes.next()).await })
            .ok()
            .flatten()
    }

    fn timer_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime with a timer")
    }

    #[test]
    fn the_changes_start_with_both_current_values_and_follow_later_ones() {
        let (install, _dir) = started();
        let runtime = timer_runtime();
        let mut changes = install.changes();

        let first = [next(&runtime, &mut changes), next(&runtime, &mut changes)];
        assert!(first.contains(&Some(InstallChange::Queue(Vec::new()))));
        assert!(first.contains(&Some(InstallChange::Pending(HashMap::new()))));

        install.uninstall("weather").expect("uninstalls");
        let Some(InstallChange::Pending(pending)) = next(&runtime, &mut changes) else {
            panic!("the uninstall is announced as a pending change");
        };
        assert!(pending.contains_key("weather"));
    }

    #[test]
    fn a_picked_file_that_is_not_a_gadget_ends_as_a_failed_request() {
        let (install, dir) = started();
        let runtime = timer_runtime();
        let mut changes = install.changes();
        let missing = dir.path().join("nothing.torchsnap");

        install.submit(&[missing], InstallOrigin::SettingsPicker);

        // The request shows as staging first and fails once its copy was
        // tried. Later items are the other channel's.
        let failed = loop {
            match next(&runtime, &mut changes) {
                Some(InstallChange::Queue(queue))
                    if matches!(
                        queue.first().map(|request| &request.state),
                        Some(RequestStateView::Failed { .. })
                    ) =>
                {
                    break true;
                }
                Some(_) => {}
                None => break false,
            }
        };
        assert!(failed, "the request ended as failed");
    }

    #[test]
    fn a_picked_gadget_archive_ends_as_a_request_ready_for_review() {
        let (install, dir) = started();
        let runtime = timer_runtime();
        let mut changes = install.changes();
        let (_built, archive) = archive_with_manifest("forecast", "1.0.0", "");
        let picked = dir.path().join("forecast.torchsnap");
        std::fs::copy(archive, &picked).expect("the archive is in place");

        install.submit(&[picked], InstallOrigin::SettingsDrop);

        let ready = loop {
            match next(&runtime, &mut changes) {
                Some(InstallChange::Queue(queue))
                    if matches!(
                        queue.first().map(|request| &request.state),
                        Some(RequestStateView::Ready { .. })
                    ) =>
                {
                    break true;
                }
                Some(_) => {}
                None => break false,
            }
        };
        assert!(ready, "the request ended as ready");
    }

    /// Waits for the first request of the queue to be ready for review.
    fn wait_ready(
        runtime: &tokio::runtime::Runtime,
        changes: &mut BoxStream<'static, InstallChange>,
    ) -> InstallRequestView {
        loop {
            match next(runtime, changes) {
                Some(InstallChange::Queue(queue)) => {
                    if let Some(request) = queue.into_iter().next()
                        && matches!(request.state, RequestStateView::Ready { .. })
                    {
                        return request;
                    }
                }
                Some(_) => {}
                None => panic!("the request never became ready"),
            }
        }
    }

    fn submit_forecast(install: &CoreInstall, dir: &tempfile::TempDir) {
        let (_built, archive) = archive_with_manifest("forecast", "1.0.0", "");
        let picked = dir.path().join("forecast.torchsnap");
        std::fs::copy(archive, &picked).expect("the archive is in place");
        install.submit(&[picked], InstallOrigin::SettingsDrop);
    }

    #[test]
    fn confirming_a_ready_request_installs_it_and_leaves_a_pending_change() {
        let (install, dir) = started();
        let runtime = timer_runtime();
        let mut changes = install.changes();
        submit_forecast(&install, &dir);
        let request = wait_ready(&runtime, &mut changes);

        install.confirm(&request.id).expect("installs");

        assert!(install.queue().is_empty());
        assert_eq!(
            install.pending().get("forecast").map(|gadget| gadget.kind),
            Some(PendingKind::Installed)
        );
    }

    #[test]
    fn confirming_an_unknown_request_fails_with_the_reason_as_detail() {
        let (install, _dir) = started();
        let error = install.confirm("nothing").expect_err("unknown request");
        assert_eq!(error.message, "The gadget was not installed");
        assert!(
            error
                .detail()
                .is_some_and(|detail| detail.contains("nothing"))
        );
    }

    #[test]
    fn dismissing_a_request_drops_it_without_installing() {
        let (install, dir) = started();
        let runtime = timer_runtime();
        let mut changes = install.changes();
        submit_forecast(&install, &dir);
        let request = wait_ready(&runtime, &mut changes);

        install.dismiss(&request.id).expect("dismisses");

        assert!(install.queue().is_empty());
        assert!(install.pending().is_empty());
    }

    #[test]
    fn restarting_leaves_the_reopen_marker_before_it_relaunches() {
        let marker = Arc::new(std::sync::Mutex::new(PathBuf::new()));
        let marker_at_relaunch = Arc::new(std::sync::Mutex::new(None));
        let relaunch: Relaunch = {
            let (marker, seen) = (Arc::clone(&marker), Arc::clone(&marker_at_relaunch));
            Arc::new(move || {
                let exists = marker.lock().expect("no panics while held").exists();
                *seen.lock().expect("no panics while held") = Some(exists);
                Ok(())
            })
        };
        let (install, dir) = started_with(relaunch);
        *marker.lock().expect("no panics while held") =
            dir.path().join("data/.reopen-gadget-settings");

        install.restart_to_apply().expect("restarts");

        assert_eq!(
            *marker_at_relaunch.lock().expect("no panics while held"),
            Some(true)
        );
    }

    #[test]
    fn a_failed_relaunch_is_an_error_with_the_reason() {
        let (install, _dir) = started_with(Arc::new(|| anyhow::bail!("not in an app bundle")));
        let error = install.restart_to_apply().expect_err("fails");
        assert_eq!(error.message, "Torchsnap did not restart");
        assert!(
            error
                .detail()
                .is_some_and(|detail| detail.contains("not in an app bundle"))
        );
    }

    /// An app data and cache directory with what a previous session
    /// left in them.
    struct Leftovers {
        _dir: tempfile::TempDir,
        data: PathBuf,
        cache: PathBuf,
        store: Arc<dyn SettingsStore>,
    }

    fn leftovers() -> Leftovers {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("data");
        let cache = dir.path().join("cache");
        let paths = InstallPaths::new(&data);
        std::fs::create_dir_all(&paths.gadgets_dir).expect("gadgets dir");
        // An uninstall of the last session: marker, state tree, settings.
        std::fs::write(paths.uninstall_marker("weather"), b"").expect("marker");
        std::fs::create_dir_all(paths.home("weather")).expect("state tree");
        // A replace backup and a staged copy nobody can refer to now.
        std::fs::write(paths.backup("forecast"), b"old").expect("backup");
        let staging = cache.join(STAGING_DIR);
        std::fs::create_dir_all(&staging).expect("staging dir");
        std::fs::write(staging.join("one.torchsnap"), b"staged").expect("staged copy");
        let store = crate::adapters::core::open_settings(&data).expect("settings open");
        store.set("enabled.weather", serde_json::json!(false));
        Leftovers {
            _dir: dir,
            data,
            cache,
            store,
        }
    }

    #[test]
    fn the_start_finishes_last_sessions_uninstalls_and_sweeps_what_it_left() {
        let left = leftovers();

        run_startup(&left.data, &left.cache, left.store.as_ref());

        let paths = InstallPaths::new(&left.data);
        assert!(!paths.uninstall_marker("weather").exists(), "marker");
        assert!(!paths.home("weather").exists(), "state tree");
        assert_eq!(left.store.get("enabled.weather"), None, "settings");
        assert!(!paths.backup("forecast").exists(), "backup");
        assert!(!left.cache.join(STAGING_DIR).exists(), "staging");
    }

    #[test]
    fn the_reopen_marker_is_taken_once() {
        let left = leftovers();
        let paths = InstallPaths::new(&left.data);
        std::fs::write(&paths.reopen_settings_marker, b"").expect("marker");

        let first = run_startup(&left.data, &left.cache, left.store.as_ref());
        let second = run_startup(&left.data, &left.cache, left.store.as_ref());

        assert!(first.reopen_settings);
        assert!(!second.reopen_settings);
    }

    #[test]
    fn a_start_without_a_marker_does_not_reopen_settings() {
        let left = leftovers();
        let startup = run_startup(&left.data, &left.cache, left.store.as_ref());
        assert!(!startup.reopen_settings);
    }
}
