// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InstallPort` over core's install queue and `GadgetInstaller`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::stream::BoxStream;
use torchsnap_core::gadget_install::{
    GadgetInstaller, InstallPaths, InstallQueue, InstallRequestView, PendingGadget, QueueContext,
    RegisteredGadgets, StagingArea, process_in_background,
};
use torchsnap_core::paths::PlatformPaths;

use crate::bridge::pump;
use crate::ports::PortError;
use crate::ports::install::{InstallChange, InstallPort};

/// Where staged copies of picked archives go, below the app's cache
/// directory.
const STAGING_DIR: &str = "install-staging";

pub struct CoreInstall {
    installer: Arc<GadgetInstaller>,
    queue: Arc<InstallQueue>,
}

impl CoreInstall {
    /// Starts the install queue over the gadgets registered at start, and
    /// queues what arrived before. `platform` resolves a gadget's command
    /// rules as loading would, so a review refuses rules loading refuses.
    pub fn start(
        app_data_dir: &Path,
        app_cache_dir: &Path,
        registered: RegisteredGadgets,
        platform: Option<Arc<PlatformPaths>>,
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
        Self { installer, queue }
    }
}

/// The failure of an install operation as the page shows it: a fixed
/// sentence for the user, core's reason for the log and a copy button.
fn failure(message: &str, error: &anyhow::Error) -> PortError {
    PortError::new(message).with_detail(format!("{error:#}"))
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
            .map_err(|error| failure("The gadget was not uninstalled", &error))
    }

    fn undo(&self, id: &str) -> Result<(), PortError> {
        self.installer
            .undo(id)
            .map(|_| ())
            .map_err(|error| failure("The change was not undone", &error))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use torchsnap_core::gadget_install::InstallOrigin;
    use torchsnap_core::gadget_install::pending::PendingKind;
    use torchsnap_core::gadget_install::queue::RequestStateView;
    use torchsnap_core::gadget_install::registered::Registration;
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
        let install = CoreInstall::start(&data, &dir.path().join("cache"), registered, None);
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
    fn a_refused_uninstall_carries_the_reason_as_detail() {
        let (install, _dir) = started();

        let error = install.uninstall("clipboard-manager").expect_err("refused");

        assert_eq!(error.message, "The gadget was not uninstalled");
        assert!(error.detail.is_some_and(|detail| !detail.is_empty()));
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

        torchsnap_core::gadget_install::submit_picked(
            &install.queue,
            &[missing.display().to_string()],
            InstallOrigin::SettingsPicker,
        );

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

        torchsnap_core::gadget_install::submit_picked(
            &install.queue,
            &[picked.display().to_string()],
            InstallOrigin::SettingsDrop,
        );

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
}
