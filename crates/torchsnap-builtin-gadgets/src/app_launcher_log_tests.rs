// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::platform::installed_apps::InstalledAppsError;
use std::path::PathBuf;
use std::thread::ThreadId;

fn install_logger() {
    torchsnap_test_support::log_capture::install();
}

/// Level and message of every record `thread` logged for the app
/// launcher, in order.
fn records_of(thread: ThreadId) -> Vec<(log::Level, String)> {
    torchsnap_test_support::log_capture::records_of(thread)
        .into_iter()
        .filter(|record| record.target.ends_with("app_launcher"))
        .map(|record| (record.level, record.message))
        .collect()
}

struct FixedDiscovery(Vec<&'static str>);

impl InstalledApps for FixedDiscovery {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        Ok(self
            .0
            .iter()
            .map(|name| DiscoveredApp {
                id: format!("/Applications/{name}.app"),
                name: name.to_string(),
                path: PathBuf::from(format!("/Applications/{name}.app")),
                bundle_id: None,
                keywords: Vec::new(),
                icon_path: None,
            })
            .collect())
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, InstalledAppsError> {
        Ok(None)
    }

    fn launch(&self, _app_id: &str, _limit: &OpenLimit) -> Result<(), InstalledAppsError> {
        Ok(())
    }
}

struct Failing;

impl InstalledApps for Failing {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        Err(InstalledAppsError::Scan("mdfind timed out".into()))
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, InstalledAppsError> {
        Ok(None)
    }

    fn launch(&self, _app_id: &str, _limit: &OpenLimit) -> Result<(), InstalledAppsError> {
        Ok(())
    }
}

struct PanickingWith(&'static str);

impl InstalledApps for PanickingWith {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        panic!("{}", self.0);
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, InstalledAppsError> {
        Ok(None)
    }

    fn launch(&self, _app_id: &str, _limit: &OpenLimit) -> Result<(), InstalledAppsError> {
        Ok(())
    }
}

fn gadget(discovery: impl InstalledApps + 'static) -> (tempfile::TempDir, AppLauncherGadget) {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let caps = Arc::new(ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: Some(Arc::new(IconCache::new(dir.path().to_path_buf()))),
        settings: None,
        frecency: None,
        path_resolver: None,
    });
    (dir, AppLauncherGadget::new(caps, discovery))
}

fn assert_start_then_finish(records: &[(log::Level, String)], count: usize) {
    let [(start_level, start), (finish_level, finish)] = records else {
        panic!("expected a start and a finish record, got {records:?}");
    };
    assert_eq!(*start_level, log::Level::Info);
    assert!(start.contains("started"), "start record: {start}");
    assert_eq!(*finish_level, log::Level::Info);
    assert!(
        finish.contains("finished") && finish.contains(&format!("{count} apps")),
        "finish record: {finish}"
    );
    assert!(
        finish.contains(" ms"),
        "finish record has no duration: {finish}"
    );
}

#[test]
fn the_initial_scan_logs_start_and_finish_with_count_and_duration() {
    install_logger();
    let (_dir, gadget) = gadget(FixedDiscovery(vec!["Safari", "Mail"]));

    gadget.enable().expect("enable succeeds");

    assert_start_then_finish(&records_of(thread::current().id()), 2);
}

#[test]
fn a_background_scan_logs_start_and_finish_with_count_and_duration() {
    install_logger();
    let (_dir, gadget) = gadget(FixedDiscovery(vec!["Safari", "Mail", "Notes"]));

    let handle = gadget
        .maybe_trigger_background_refresh()
        .expect("the first search starts a refresh");
    let thread_id = handle.thread().id();
    handle.join().expect("refresh thread does not panic");

    assert_start_then_finish(&records_of(thread_id), 3);
}

#[test]
fn a_failed_scan_logs_start_and_no_finish() {
    install_logger();
    let (_dir, gadget) = gadget(Failing);

    gadget.enable().expect("enable reports failures by log");

    let records = records_of(thread::current().id());
    assert_eq!(records.len(), 2, "records: {records:?}");
    assert!(records[0].1.contains("started"));
    assert_eq!(records[1].0, log::Level::Warn);
    assert!(records[1].1.contains("mdfind timed out"));
}

#[test]
fn a_panicking_refresh_logs_the_panic_message_as_an_error() {
    install_logger();
    let (_dir, gadget) = gadget(PanickingWith("backend lost the plot"));

    let handle = gadget
        .maybe_trigger_background_refresh()
        .expect("the first search starts a refresh");
    let thread_id = handle.thread().id();
    assert!(handle.join().is_err(), "the refresh thread did not panic");

    let errors: Vec<_> = records_of(thread_id)
        .into_iter()
        .filter(|(level, _)| *level == log::Level::Error)
        .collect();
    assert_eq!(errors.len(), 1, "error records: {errors:?}");
    assert!(
        errors[0].1.contains("backend lost the plot"),
        "error record: {}",
        errors[0].1
    );
}

#[test]
fn a_rescan_logs_start_and_finish_with_count_and_duration() {
    install_logger();
    let (_dir, gadget) = gadget(FixedDiscovery(vec!["Safari", "Mail"]));

    gadget
        .settings_action("rescan")
        .expect("the page's action answers");

    let records = records_of(thread::current().id());
    assert_start_then_finish(&records, 2);
    assert!(
        records[0].1.starts_with("rescan "),
        "the records name the rescan: {records:?}"
    );
}

#[test]
fn a_failed_rescan_logs_a_warning_with_the_cause() {
    install_logger();
    let (_dir, gadget) = gadget(Failing);

    gadget
        .settings_action("rescan")
        .expect("a failed rescan is a reply, not an error");

    let records = records_of(thread::current().id());
    assert_eq!(records.len(), 2, "records: {records:?}");
    assert!(records[0].1.contains("started"));
    assert_eq!(records[1].0, log::Level::Warn);
    assert!(records[1].1.contains("mdfind timed out"));
}
