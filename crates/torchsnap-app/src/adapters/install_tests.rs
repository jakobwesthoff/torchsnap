// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::time::Duration;

use std::path::PathBuf;

use torchsnap_base::settings::SettingsStore;
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_services::gadget_source::test_helpers::archive_with_manifest;
use torchsnap_install::InstallOrigin;
use torchsnap_install::pending::PendingKind;
use torchsnap_install::queue::RequestStateView;
use torchsnap_install::registered::Registration;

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
            api = "0.19"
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
    let paths = InstallPaths::new(&data, &dir.path().join("cache"));
    std::fs::create_dir_all(&paths.gadgets_dir).expect("gadgets dir");
    let (_built, archive) = archive_with_manifest("weather", "1.0.0", "");
    std::fs::copy(archive, paths.archive(&gid("weather"))).expect("the archive is in place");
    let registered = RegisteredGadgets::from_entries([(
        gid("weather"),
        Registration::User {
            manifest: Box::new(weather()),
            is_directory: false,
        },
    )]);
    let install = CoreInstall::start(
        &data,
        &dir.path().join("cache"),
        registered,
        None,
        Vec::new(),
        Arc::new(torchsnap_install::provenance::NoProvenance),
        relaunch,
    );
    (install, dir)
}

#[test]
fn nothing_is_queued_or_pending_at_the_start() {
    let (install, _dir) = started();
    assert!(install.queue().is_empty());
    assert!(install.pending().is_empty());
}

#[test]
fn an_uninstall_leaves_a_pending_change() {
    let (install, dir) = started();

    install.uninstall(&gid("weather")).expect("uninstalls");
    assert_eq!(
        install.pending().get("weather").map(|gadget| gadget.kind),
        Some(PendingKind::Uninstalled)
    );
    assert!(
        !InstallPaths::new(&dir.path().join("data"), &dir.path().join("cache"))
            .archive(&gid("weather"))
            .exists()
    );
}

#[test]
fn a_failed_load_is_uninstalled_by_its_archive_path() {
    let (install, dir) = started();
    let paths = InstallPaths::new(&dir.path().join("data"), &dir.path().join("cache"));
    let (_built, broken) = archive_with_manifest("tides", "nightly", "");
    std::fs::copy(&broken, paths.archive(&gid("tides"))).expect("the broken archive is in place");
    let path = paths.archive(&gid("tides"));

    assert_eq!(install.unloaded_gadget_id(&path), Some(gid("tides")));
    install.uninstall_unloaded(&path).expect("uninstalls");
    assert_eq!(
        install.pending().get("tides").map(|gadget| gadget.kind),
        Some(PendingKind::Uninstalled)
    );
    assert!(!path.exists());
}

#[test]
fn the_archive_of_a_loaded_gadget_is_not_uninstalled_as_a_failed_load() {
    let (install, dir) = started();
    let path = InstallPaths::new(&dir.path().join("data"), &dir.path().join("cache"))
        .archive(&gid("weather"));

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

    let error = install
        .uninstall(&gid("app-torchsnap-clipboard-manager"))
        .expect_err("refused");

    assert_eq!(error.message, "The gadget was not uninstalled");
    assert!(error.detail().is_some_and(|detail| !detail.is_empty()));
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

    install.uninstall(&gid("weather")).expect("uninstalls");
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
    let error = install
        .confirm(&InstallRequestId::new("nothing"))
        .expect_err("unknown request");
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
    *marker.lock().expect("no panics while held") = dir.path().join("data/.reopen-gadget-settings");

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
    let paths = InstallPaths::new(&data, &cache);
    std::fs::create_dir_all(&paths.gadgets_dir).expect("gadgets dir");
    // An uninstall of the last session: marker, state tree, compiled
    // code, settings.
    std::fs::write(paths.uninstall_marker(&gid("weather")), b"").expect("marker");
    std::fs::create_dir_all(paths.home(&gid("weather"))).expect("state tree");
    std::fs::create_dir_all(paths.compile_cache(&gid("weather"))).expect("compiled code");
    // A staged copy nobody can refer to now.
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

    let paths = InstallPaths::new(&left.data, &left.cache);
    assert!(!paths.uninstall_marker(&gid("weather")).exists(), "marker");
    assert!(!paths.home(&gid("weather")).exists(), "state tree");
    assert!(
        !paths.compile_cache(&gid("weather")).exists(),
        "compiled code"
    );
    assert_eq!(left.store.get("enabled.weather"), None, "settings");
    assert!(!left.cache.join(STAGING_DIR).exists(), "staging");
}

#[test]
fn the_start_moves_the_state_of_a_renamed_gadget_to_its_new_id() {
    let left = leftovers();
    let paths = InstallPaths::new(&left.data, &left.cache);
    std::fs::create_dir_all(paths.home(&gid("calculator"))).expect("state tree");
    left.store
        .set("enabled.calculator", serde_json::json!(false));

    run_startup(&left.data, &left.cache, left.store.as_ref());

    assert!(paths.home(&gid("app-torchsnap-calculator")).exists());
    assert!(!paths.home(&gid("calculator")).exists());
    assert_eq!(
        left.store.get("enabled.app-torchsnap-calculator"),
        Some(serde_json::json!(false))
    );
    assert_eq!(left.store.get("enabled.calculator"), None);
}

/// The history under the old id moves to the new id and is deleted there,
/// in one start.
#[test]
fn the_start_deletes_the_history_it_has_just_moved_from_the_old_id() {
    let left = leftovers();
    let paths = InstallPaths::new(&left.data, &left.cache);
    let old = paths.home(&gid("clipboard-manager"));
    std::fs::create_dir_all(old.join("sql")).expect("state tree");
    std::fs::create_dir_all(old.join("files")).expect("files");
    std::fs::write(old.join("sql/clipboard.sqlite3"), b"x").expect("history");

    let records = crate::test_support::log_capture::logged_during(|| {
        run_startup(&left.data, &left.cache, left.store.as_ref());
    });

    let home = paths.home(&gid("app-torchsnap-clipboard-manager"));
    assert!(home.join("sql").exists(), "moved");
    assert!(!home.join("sql/clipboard.sqlite3").exists());
    assert!(!home.join("files").exists());
    let said: Vec<_> = records
        .iter()
        .filter(|record| record.message.contains("clipboard history"))
        .map(|record| (record.level, record.message.as_str()))
        .collect();
    assert_eq!(
        said,
        [(
            log::Level::Info,
            "Deleted the clipboard history of earlier versions: the Clipboard gadget now keeps its own"
        )]
    );
    let deleted = records
        .iter()
        .find(|record| record.message.contains("clipboard history"))
        .expect("asserted above");
    assert_eq!(
        deleted.field("reason"),
        "the Clipboard gadget keeps its own"
    );
}

#[test]
fn a_start_that_cannot_delete_the_old_history_warns_and_goes_on() {
    let left = leftovers();
    let paths = InstallPaths::new(&left.data, &left.cache);
    let stuck = paths
        .home(&gid("app-torchsnap-clipboard-manager"))
        .join("sql/clipboard.sqlite3");
    std::fs::create_dir_all(&stuck).expect("a folder in place of the database");
    std::fs::write(&paths.reopen_settings_marker, b"").expect("marker");

    let mut reopen_settings = false;
    let records = crate::test_support::log_capture::logged_during(|| {
        reopen_settings = run_startup(&left.data, &left.cache, left.store.as_ref()).reopen_settings;
    });

    assert!(reopen_settings, "the steps after it run");
    let warnings: Vec<&str> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    let [warning] = warnings[..] else {
        panic!("one warning, got {warnings:?}");
    };
    assert!(
        warning.starts_with("Could not delete the clipboard history of earlier versions: remove ")
            && warning.contains(&stuck.display().to_string()),
        "{warning}"
    );
}

/// A gadget of the user under an old id that the last session
/// uninstalled loses its state at this start. None of it arrives under
/// the new id.
#[test]
fn an_uninstall_under_an_old_id_deletes_the_state_before_the_move() {
    let left = leftovers();
    let paths = InstallPaths::new(&left.data, &left.cache);
    std::fs::write(paths.uninstall_marker(&gid("hello-world")), b"").expect("marker");
    std::fs::create_dir_all(paths.home(&gid("hello-world"))).expect("state tree");
    left.store
        .set("enabled.hello-world", serde_json::json!(true));

    run_startup(&left.data, &left.cache, left.store.as_ref());

    assert!(!paths.home(&gid("hello-world")).exists());
    assert!(!paths.home(&gid("app-torchsnap-hello-world")).exists());
    assert_eq!(left.store.get("enabled.hello-world"), None);
    assert_eq!(left.store.get("enabled.app-torchsnap-hello-world"), None);
}

#[test]
fn the_reopen_marker_is_taken_once() {
    let left = leftovers();
    let paths = InstallPaths::new(&left.data, &left.cache);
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

// =========================================================
// Provenance
// =========================================================

#[test]
fn the_provenance_is_what_the_platform_recorded_for_the_archive() {
    let fake = torchsnap_platform::fake::Fake::new();
    let archive = PathBuf::from("/downloads/weather.torchsnap");
    fake.state().download_origins.insert(
        archive.clone(),
        torchsnap_platform::DownloadOrigin {
            download_url: Some("https://example.com/weather.torchsnap".to_owned()),
            referrer_url: Some("https://example.com/".to_owned()),
            downloaded_by: Some("Safari".to_owned()),
        },
    );
    let source = PlatformProvenance::new(fake.platform().downloads);

    assert_eq!(
        source.provenance(&archive),
        Some(Provenance {
            download_url: Some("https://example.com/weather.torchsnap".to_owned()),
            referrer_url: Some("https://example.com/".to_owned()),
            downloaded_by: Some("Safari".to_owned()),
        })
    );
    assert_eq!(
        source.provenance(Path::new("/downloads/other.torchsnap")),
        None
    );
}

#[test]
fn a_platform_that_cannot_say_gives_no_provenance() {
    let fake = torchsnap_platform::fake::Fake::new();
    let archive = PathBuf::from("/downloads/weather.torchsnap");
    fake.state().download_origins.insert(
        archive.clone(),
        torchsnap_platform::DownloadOrigin::default(),
    );
    fake.fail("Downloads::origin");
    let source = PlatformProvenance::new(fake.platform().downloads);

    assert_eq!(source.provenance(&archive), None);
}
