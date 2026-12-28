// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::ports::installed_apps::InstalledAppsError;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_services::caps::OpenerCap;
use torchsnap_gadget_services::host_api::commands::types::Action;
use torchsnap_gadget_services::host_api::host::{HostError, OpenLimit};

#[test]
fn app_opens_on_enter_and_reveals_on_cmd_enter() {
    let actions = app_actions("/Applications/Safari.app");
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Open",
            Command::Open("/Applications/Safari.app".into())
        ))
    );
    assert_eq!(
        actions.secondary,
        Some(Action::labeled(
            "Reveal in Finder",
            Command::Reveal("/Applications/Safari.app".into())
        ))
    );
    assert_eq!(actions.iter().count(), 2);
}

// =========================================================
// Refresh scheduling
//
// The gadget runs against a scripted `InstalledApps` and a real
// `IconCache` on a temporary directory. Tests that need the
// refresh thread's end call `maybe_trigger_background_refresh`
// and join the handle it returns, so nothing waits on a timer.
// =========================================================

/// How long a test waits for the refresh thread to announce a
/// call before it fails, so a refresh that never starts fails the
/// test and does not hang the suite.
const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// The target and limit of every launch or reveal a test double saw.
type Opens = Arc<Mutex<Vec<(String, OpenLimit)>>>;

/// Answers `discover` from a script, one entry per call. Once
/// the script is empty every call fails, so a refresh the test
/// did not expect shows up in the call count and not as a panic
/// in the refresh thread.
struct ScriptedDiscovery {
    script: Mutex<VecDeque<Result<Vec<DiscoveredApp>, InstalledAppsError>>>,
    calls: Arc<AtomicUsize>,
    /// The calls inside `discover` right now, and the most there ever
    /// were at once.
    in_flight: AtomicUsize,
    most_at_once: Arc<AtomicUsize>,
    started: Option<Mutex<Sender<()>>>,
    release: Option<Mutex<Receiver<()>>>,
    /// The id and limit of every launch.
    launches: Opens,
    /// Every launch fails as the platform would for an id it lacks.
    launch_fails: bool,
}

impl ScriptedDiscovery {
    fn new(
        script: Vec<Result<Vec<DiscoveredApp>, InstalledAppsError>>,
    ) -> (Self, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let discovery = Self {
            script: Mutex::new(script.into()),
            calls: Arc::clone(&calls),
            in_flight: AtomicUsize::new(0),
            most_at_once: Arc::new(AtomicUsize::new(0)),
            started: None,
            release: None,
            launches: Arc::new(Mutex::new(Vec::new())),
            launch_fails: false,
        };
        (discovery, calls)
    }

    /// The id and limit of every launch, as the discovery sees them.
    fn launches(&self) -> Opens {
        Arc::clone(&self.launches)
    }

    /// The most calls that were inside `discover` at the same time.
    fn most_at_once(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.most_at_once)
    }

    /// Send a message on every call, as soon as it begins.
    fn announcing_calls(mut self) -> (Self, Receiver<()>) {
        let (tx, rx) = channel();
        self.started = Some(Mutex::new(tx));
        (self, rx)
    }

    /// Hold every call until the returned sender sends.
    fn held_until_released(mut self) -> (Self, Sender<()>) {
        let (tx, rx) = channel();
        self.release = Some(Mutex::new(rx));
        (self, tx)
    }
}

impl InstalledApps for ScriptedDiscovery {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now_in_flight = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_at_once.fetch_max(now_in_flight, Ordering::SeqCst);
        if let Some(started) = &self.started {
            torchsnap_base::best_effort::discard(
                started.lock().expect("sender lock").send(()),
                "the receiver may be gone",
            );
        }
        if let Some(release) = &self.release {
            release
                .lock()
                .expect("receiver lock")
                .recv()
                .expect("the test releases the call");
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.script
            .lock()
            .expect("script lock")
            .pop_front()
            .unwrap_or_else(|| Err(InstalledAppsError::Scan("script exhausted".into())))
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<crate::ports::icon::SystemIcon>, InstalledAppsError> {
        Ok(Some(crate::ports::icon::SystemIcon::Picture(
            image::DynamicImage::new_rgba8(16, 16),
        )))
    }

    fn launch(&self, app_id: &str, limit: &OpenLimit) -> Result<(), InstalledAppsError> {
        self.launches
            .lock()
            .expect("launch lock")
            .push((app_id.to_owned(), limit.clone()));
        if self.launch_fails {
            return Err(InstalledAppsError::Launch(
                format!("no app {app_id} was discovered").into(),
            ));
        }
        Ok(())
    }
}

fn app(name: &str) -> DiscoveredApp {
    DiscoveredApp {
        id: format!("/Applications/{name}.app"),
        name: name.to_string(),
        path: PathBuf::from(format!("/Applications/{name}.app")),
        bundle_id: Some(format!("test.{name}")),
        keywords: Vec::new(),
        icon_path: None,
    }
}

fn failure() -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
    Err(InstalledAppsError::Scan("discovery failed".into()))
}

fn caps_with_icons_in(icon_dir: &Path) -> Arc<ProvisionedCaps> {
    Arc::new(ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: Some(Arc::new(IconCache::new(icon_dir.to_path_buf()))),
        settings: None,
        frecency: None,
        path_resolver: None,
    })
}

fn gadget_with(icon_dir: &Path, discovery: ScriptedDiscovery) -> AppLauncherGadget {
    AppLauncherGadget::new(caps_with_icons_in(icon_dir), discovery)
}

/// Caps with an icon cache in `icon_dir` and an opener whose reveals
/// answer with `reveal`. The opener keeps the path and limit of each.
fn caps_revealing(
    icon_dir: &Path,
    reveal: fn() -> Result<(), HostError>,
) -> (Arc<ProvisionedCaps>, Opens) {
    let reveals = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&reveals);
    let opener = OpenerCap::from_closures(
        OpenerPermissionsDef {
            schemes: vec![],
            open_path: false,
            reveal_path: true,
        },
        Box::new(|_, _| Ok(())),
        Box::new(|_, _| Ok(())),
        Box::new(move |path: &str, limit: &OpenLimit| {
            kept.lock()
                .expect("the reveals are not poisoned")
                .push((path.to_owned(), limit.clone()));
            reveal()
        }),
    );
    let caps = Arc::new(ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: Some(Arc::new(IconCache::new(icon_dir.to_path_buf()))),
        settings: None,
        frecency: None,
        path_resolver: None,
    });
    (caps, reveals)
}

/// Checks that `limit`, set between `before` and `after`, waits for the
/// system at most `OPEN_TIMEOUT` from the call and cannot be cancelled.
fn assert_open_wait(limit: &OpenLimit, before: Instant, after: Instant) {
    assert!(limit.cancel.is_none(), "nothing cancels the open");
    let deadline = limit.deadline.expect("the open has a deadline");
    assert!(
        before + OPEN_TIMEOUT <= deadline && deadline <= after + OPEN_TIMEOUT,
        "the deadline is OPEN_TIMEOUT after the call"
    );
}

#[test]
fn an_app_opens_by_its_id_through_the_discovery_within_the_open_wait() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _calls) = ScriptedDiscovery::new(vec![]);
    let launches = discovery.launches();
    let gadget = gadget_with(dir.path(), discovery);

    let before = Instant::now();
    gadget
        .execute(
            &encoded(Command::Open("org.gnome.Calculator.desktop".into())),
            None,
        )
        .expect("the discovery launches it");
    let after = Instant::now();

    let launches = launches.lock().expect("launch lock");
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].0, "org.gnome.Calculator.desktop");
    assert_open_wait(&launches[0].1, before, after);
}

#[test]
fn a_refused_launch_names_the_step_and_shows_why() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (mut discovery, _calls) = ScriptedDiscovery::new(vec![]);
    discovery.launch_fails = true;
    let gadget = gadget_with(dir.path(), discovery);

    let open = gadget
        .execute(
            &encoded(Command::Open("/Applications/Gone.app".into())),
            None,
        )
        .expect_err("the discovery refuses");

    assert_eq!(
        format!("{open:#}"),
        "open application: launch an application: no app /Applications/Gone.app was discovered"
    );
}

#[test]
fn an_app_is_revealed_at_its_path_within_the_open_wait() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let mut calculator = app("Calculator");
    calculator.id = "org.gnome.Calculator.desktop".to_owned();
    calculator.path = PathBuf::from("/usr/share/applications/org.gnome.Calculator.desktop");
    let (discovery, _calls) = ScriptedDiscovery::new(vec![Ok(vec![calculator])]);
    let (caps, reveals) = caps_revealing(dir.path(), || Ok(()));
    let gadget = AppLauncherGadget::new(caps, discovery);
    gadget.enable().expect("discovery succeeds");

    let before = Instant::now();
    gadget
        .execute(
            &encoded(Command::Reveal("org.gnome.Calculator.desktop".into())),
            None,
        )
        .expect("the opener reveals it");
    let after = Instant::now();

    let reveals = reveals.lock().expect("the reveals are not poisoned");
    assert_eq!(reveals.len(), 1);
    assert_eq!(
        reveals[0].0,
        "/usr/share/applications/org.gnome.Calculator.desktop"
    );
    assert_open_wait(&reveals[0].1, before, after);
}

#[test]
fn a_refused_reveal_names_the_step_and_shows_what_the_host_reported() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _calls) = ScriptedDiscovery::new(vec![Ok(vec![app("Gone")])]);
    let (caps, _reveals) = caps_revealing(dir.path(), || {
        Err(HostError::RevealPath("no such bundle".into()))
    });
    let gadget = AppLauncherGadget::new(caps, discovery);
    gadget.enable().expect("discovery succeeds");

    let reveal = gadget
        .execute(
            &encoded(Command::Reveal("/Applications/Gone.app".into())),
            None,
        )
        .expect_err("the opener refuses");

    assert_eq!(
        format!("{reveal:#}"),
        "reveal application in file manager: backend failure: no such bundle"
    );
}

#[test]
fn an_app_the_last_discovery_did_not_list_is_not_revealed() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _calls) = ScriptedDiscovery::new(vec![Ok(vec![app("Safari")])]);
    let (caps, reveals) = caps_revealing(dir.path(), || Ok(()));
    let gadget = AppLauncherGadget::new(caps, discovery);
    gadget.enable().expect("discovery succeeds");

    let reveal = gadget
        .execute(
            &encoded(Command::Reveal("/Applications/Gone.app".into())),
            None,
        )
        .expect_err("not listed");

    assert_eq!(
        format!("{reveal:#}"),
        "reveal application in file manager: the app /Applications/Gone.app is not listed"
    );
    assert!(reveals.lock().expect("not poisoned").is_empty());
}

#[test]
fn an_apps_keywords_reach_its_entry() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let mut files = app("Dateien");
    files.keywords = vec!["Files".to_owned(), "folder".to_owned()];
    let (discovery, _calls) = ScriptedDiscovery::new(vec![Ok(vec![files])]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    let entries = gadget.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].keywords, ["Files", "folder"]);
}

/// `command` as an entry's action carries it.
fn encoded(command: Command) -> String {
    serde_json::to_string(&command).expect("a command of strings encodes")
}

#[test]
fn an_entry_carries_its_apps_texts_and_actions() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _calls) = ScriptedDiscovery::new(vec![Ok(vec![app("Safari")])]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    let entries = gadget.entries();

    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.title, "Safari");
    assert_eq!(entry.subtitle.as_deref(), Some("/Applications/Safari.app"));
    let actions = app_actions("/Applications/Safari.app")
        .try_map(|command| Ok::<_, serde_json::Error>(encoded(command)))
        .expect("the commands encode");
    assert_eq!(entry.actions, actions);
}

#[test]
fn an_app_without_an_icon_shows_the_rocket() {
    let mut safari = app("Safari");
    safari.icon_path = None;
    assert_eq!(
        catalog_entry(&safari).icon,
        Some(Icon::HeroIcon("rocket-launch".into()))
    );
    safari.icon_path = Some("/icons/safari.webp".into());
    assert_eq!(
        catalog_entry(&safari).icon,
        Some(Icon::AssetIcon("/icons/safari.webp".into()))
    );
}

#[test]
fn every_search_shares_the_catalog_until_a_discovery_replaces_it() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) =
        ScriptedDiscovery::new(vec![Ok(vec![app("One")]), Ok(vec![app("One"), app("New")])]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    let first = gadget.entries();
    assert!(Arc::ptr_eq(&first, &gadget.entries()));

    rescan(&gadget);
    let after = gadget.entries();
    assert!(!Arc::ptr_eq(&first, &after));
    assert_eq!(after.len(), 2);
}

#[test]
fn a_command_that_does_not_decode_runs_nothing() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _calls) = ScriptedDiscovery::new(vec![]);
    let launches = discovery.launches();
    let gadget = gadget_with(dir.path(), discovery);

    let error = gadget
        .execute("{\"Launch\":\"Safari\"}", None)
        .expect_err("no such command");

    assert_eq!(error.to_string(), "command decode");
    assert!(launches.lock().expect("launch lock").is_empty());
}

#[test]
fn the_gadget_asks_the_opener_for_reveals_only() {
    let opener = AppLauncherGadget::cap_requests()
        .into_iter()
        .find_map(|request| match request {
            CapRequest::Opener { permissions } => Some(permissions),
            _ => None,
        })
        .expect("the gadget asks for the opener");
    assert!(!opener.open_path);
    assert!(opener.reveal_path);
}

/// The ids of the cached apps, read without triggering a refresh.
fn cached_ids(gadget: &AppLauncherGadget) -> Vec<String> {
    let cache = gadget.cache.read().expect("app cache not poisoned");
    cache.apps.iter().map(|app| app.id.clone()).collect()
}

fn cached_icon_paths(gadget: &AppLauncherGadget) -> Vec<String> {
    let cache = gadget.cache.read().expect("app cache not poisoned");
    cache
        .apps
        .iter()
        .filter_map(|app| app.icon_path.clone())
        .collect()
}

/// Every file below `dir`, recursively.
fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries {
        let path = entry.expect("directory entry is readable").path();
        if path.is_dir() {
            found.extend(files_below(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn trigger_and_join(gadget: &AppLauncherGadget) {
    gadget
        .maybe_trigger_background_refresh()
        .expect("a refresh was due and started")
        .join()
        .expect("refresh thread does not panic");
}

/// Clear both gates so the next trigger is due.
fn make_due(gadget: &AppLauncherGadget) {
    gadget.last_refresh_unix_seconds.store(0, Ordering::SeqCst);
    gadget
        .retry_not_before_unix_seconds
        .store(0, Ordering::SeqCst);
}

/// Whether a discovery holds the gadget's gate.
fn a_discovery_runs(gadget: &AppLauncherGadget) -> bool {
    *gadget
        .discovering
        .running
        .lock()
        .expect("the gate is not poisoned")
}

#[test]
fn a_failed_refresh_is_not_retried_by_the_next_search() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![failure()]);
    let gadget = gadget_with(dir.path(), discovery);

    trigger_and_join(&gadget);
    let second = gadget.maybe_trigger_background_refresh();

    assert!(
        second.is_none(),
        "a search right after a failure spawned a refresh"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failed_refresh_sets_the_retry_stamp_thirty_seconds_ahead() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![failure()]);
    let gadget = gadget_with(dir.path(), discovery);

    let before = now_unix_seconds();
    trigger_and_join(&gadget);
    let after = now_unix_seconds();

    let stamp = gadget.retry_not_before_unix_seconds.load(Ordering::SeqCst);
    assert!(
        (before + RETRY_INTERVAL_SECS..=after + RETRY_INTERVAL_SECS).contains(&stamp),
        "stamp {stamp} outside [{before}+30, {after}+30]"
    );
}

#[test]
fn a_failed_refresh_leaves_the_last_success_time_alone() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.last_refresh_unix_seconds.store(1, Ordering::SeqCst);

    trigger_and_join(&gadget);

    assert_eq!(gadget.last_refresh_unix_seconds.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failed_refresh_is_retried_once_the_stamp_has_passed() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![failure(), failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    trigger_and_join(&gadget);
    gadget
        .retry_not_before_unix_seconds
        .store(now_unix_seconds() - 1, Ordering::SeqCst);

    trigger_and_join(&gadget);

    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_failed_retry_after_a_failed_startup_backs_off() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![failure(), failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget
        .enable()
        .expect("a failed discovery is logged, not raised");

    trigger_and_join(&gadget);
    let third = gadget.maybe_trigger_background_refresh();

    assert!(
        third.is_none(),
        "a search after the failed retry spawned a refresh"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn the_first_search_retries_a_failed_startup_discovery() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![failure(), failure()]);
    let (discovery, started) = discovery.announcing_calls();
    let gadget = gadget_with(dir.path(), discovery);
    gadget
        .enable()
        .expect("a failed discovery is logged, not raised");
    started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("enable() called discover");

    gadget.entries();

    started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the search started a second discovery");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_search_during_a_running_refresh_spawns_nothing() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![failure()]);
    let (discovery, started) = discovery.announcing_calls();
    let (discovery, release) = discovery.held_until_released();
    let gadget = gadget_with(dir.path(), discovery);

    let running = gadget
        .maybe_trigger_background_refresh()
        .expect("the first search starts a refresh");
    started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the refresh reached discover");
    assert!(
        a_discovery_runs(&gadget),
        "the flag is held while the refresh runs"
    );
    assert_eq!(
        gadget.retry_not_before_unix_seconds.load(Ordering::SeqCst),
        0
    );
    let second = gadget.maybe_trigger_background_refresh();
    release.send(()).expect("the refresh is waiting");
    running.join().expect("refresh thread does not panic");

    assert!(
        second.is_none(),
        "a search during a refresh spawned another"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// A discovery that panics, as a bug in a platform backend would.
struct PanickingDiscovery;

impl InstalledApps for PanickingDiscovery {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        panic!("discovery panics on purpose");
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<crate::ports::icon::SystemIcon>, InstalledAppsError> {
        Ok(None)
    }

    fn launch(&self, _app_id: &str, _limit: &OpenLimit) -> Result<(), InstalledAppsError> {
        Ok(())
    }
}

/// Start a refresh that panics and wait for its thread to end.
fn panicking_refresh() -> (AppLauncherGadget, i64, i64) {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let gadget = AppLauncherGadget::new(caps_with_icons_in(dir.path()), PanickingDiscovery);

    let before = now_unix_seconds();
    let handle = gadget
        .maybe_trigger_background_refresh()
        .expect("the first search starts a refresh");
    assert!(handle.join().is_err(), "the refresh thread did not panic");

    (gadget, before, now_unix_seconds())
}

#[test]
fn a_panicking_refresh_releases_the_refresh_flag() {
    let (gadget, _, _) = panicking_refresh();

    assert!(
        !a_discovery_runs(&gadget),
        "the refresh flag stays set after a panic"
    );
}

#[test]
fn a_panicking_refresh_sets_the_retry_stamp() {
    let (gadget, before, after) = panicking_refresh();

    let stamp = gadget.retry_not_before_unix_seconds.load(Ordering::SeqCst);
    assert!(
        (before + RETRY_INTERVAL_SECS..=after + RETRY_INTERVAL_SECS).contains(&stamp),
        "stamp {stamp} outside [{before}+30, {after}+30]"
    );
    assert!(
        gadget.maybe_trigger_background_refresh().is_none(),
        "a search right after a panic spawned a refresh"
    );
}

#[test]
fn a_search_inside_the_retry_window_releases_the_refresh_flag() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![failure(), failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    trigger_and_join(&gadget);

    let blocked = gadget.maybe_trigger_background_refresh();
    assert!(
        blocked.is_none(),
        "a search inside the window spawned a refresh"
    );
    gadget
        .retry_not_before_unix_seconds
        .store(now_unix_seconds() - 1, Ordering::SeqCst);

    trigger_and_join(&gadget);
}

#[test]
fn a_search_inside_the_success_interval_releases_the_refresh_flag() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![Ok(vec![app("One")]), failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    let blocked = gadget.maybe_trigger_background_refresh();
    assert!(
        blocked.is_none(),
        "a search inside the interval spawned a refresh"
    );
    make_due(&gadget);

    trigger_and_join(&gadget);
}

#[test]
fn a_failed_refresh_keeps_the_list_and_the_icon_files() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) =
        ScriptedDiscovery::new(vec![Ok(vec![app("One"), app("Two")]), failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");
    let ids = cached_ids(&gadget);
    let icons = cached_icon_paths(&gadget);
    assert_eq!(ids.len(), 2);
    assert_eq!(icons.len(), 2);
    make_due(&gadget);

    trigger_and_join(&gadget);

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(cached_ids(&gadget), ids);
    assert_eq!(cached_icon_paths(&gadget), icons);
    assert_eq!(files_below(dir.path()).len(), 2);
    assert!(icons.iter().all(|path| Path::new(path).exists()));
}

#[test]
fn a_failed_startup_discovery_keeps_the_icons_of_an_earlier_run() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (earlier, _) = ScriptedDiscovery::new(vec![Ok(vec![app("One"), app("Two")])]);
    gadget_with(dir.path(), earlier)
        .enable()
        .expect("discovery succeeds");
    assert_eq!(files_below(dir.path()).len(), 2);

    let (later, _) = ScriptedDiscovery::new(vec![failure()]);
    let gadget = gadget_with(dir.path(), later);
    gadget
        .enable()
        .expect("a failed discovery is logged, not raised");

    assert!(cached_ids(&gadget).is_empty());
    assert_eq!(files_below(dir.path()).len(), 2);
}

#[test]
fn the_next_successful_refresh_replaces_the_list_and_drops_old_icons() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![
        Ok(vec![app("One"), app("Two")]),
        failure(),
        Ok(vec![app("Three")]),
    ]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");
    make_due(&gadget);
    trigger_and_join(&gadget);
    make_due(&gadget);

    trigger_and_join(&gadget);

    assert_eq!(cached_ids(&gadget), ["/Applications/Three.app"]);
    assert_eq!(files_below(dir.path()).len(), 1);
}

#[test]
fn a_successful_refresh_after_a_failure_waits_the_long_interval() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![failure(), Ok(vec![app("One")])]);
    let gadget = gadget_with(dir.path(), discovery);
    trigger_and_join(&gadget);
    make_due(&gadget);

    let before = now_unix_seconds();
    trigger_and_join(&gadget);
    let after = now_unix_seconds();

    let last = gadget.last_refresh_unix_seconds.load(Ordering::SeqCst);
    assert!(
        (before..=after).contains(&last),
        "last_refresh_unix_seconds {last} outside [{before}, {after}]"
    );
    assert_eq!(
        gadget.retry_not_before_unix_seconds.load(Ordering::SeqCst),
        0
    );
    assert!(gadget.maybe_trigger_background_refresh().is_none());
}

#[test]
fn entries_lists_the_cached_apps_and_leaves_the_refresh_flag_clear() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![Ok(vec![app("One")])]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    let entries = gadget.entries();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "/Applications/One.app");
    assert!(!a_discovery_runs(&gadget));
}

// =========================================================
// The due check
// =========================================================

#[test]
fn a_refresh_is_due_after_the_success_interval() {
    assert!(!refresh_is_due(1299, 1000, 0));
    assert!(refresh_is_due(1300, 1000, 0));
}

#[test]
fn a_refresh_waits_while_the_retry_stamp_lies_ahead() {
    let now = 10_000;
    assert!(refresh_is_due(now, 0, now - 1));
    assert!(refresh_is_due(now, 0, now));
    assert!(!refresh_is_due(now, 0, now + 1));
    assert!(!refresh_is_due(now, 0, now + RETRY_INTERVAL_SECS));
}

#[test]
fn a_retry_stamp_further_ahead_than_the_retry_interval_is_ignored() {
    let now = 10_000;
    assert!(refresh_is_due(now, 0, now + RETRY_INTERVAL_SECS + 1));
    assert!(refresh_is_due(now, 0, now + 10_000));
}

// =========================================================
// Rescan from the settings page
// =========================================================

/// How long a test watches for a call that must wait not to reach
/// `discover`. A call that does not wait reaches it at once.
const NO_CALL_WINDOW: Duration = Duration::from_millis(300);

fn rescan(
    gadget: &AppLauncherGadget,
) -> torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply {
    gadget
        .settings_action("rescan", None)
        .expect("the page's action answers")
}

#[test]
fn the_page_holds_one_rescan_button_without_a_confirmation() {
    use torchsnap_base::settings::page::{ActionStyle, GadgetNamespace, Item};

    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![]);
    let page = gadget_with(dir.path(), discovery)
        .settings_page()
        .expect("the gadget has a page");

    page.validate(&GadgetNamespace::new(Default::default(), []))
        .expect("the page is valid");
    let [section] = page.sections.as_slice() else {
        panic!("one section, got {}", page.sections.len());
    };
    let [
        Item::Action {
            action,
            style,
            button,
            confirm,
            description,
            ..
        },
    ] = section.items.as_slice()
    else {
        panic!("one action item");
    };
    assert_eq!(action, "rescan");
    assert_eq!(*style, ActionStyle::Normal);
    assert_eq!(button.as_deref(), Some("Rescan now"));
    assert_eq!(*confirm, None);
    assert!(
        description
            .as_deref()
            .is_some_and(|text| text.contains("every 5 minutes")),
        "the note names the background refresh: {description:?}"
    );
}

#[test]
fn a_rescan_replaces_the_list_and_the_icons_and_reports_the_count() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![
        Ok(vec![app("One"), app("Two")]),
        Ok(vec![app("Two"), app("Three"), app("Four")]),
    ]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    let reply = rescan(&gadget);

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(reply.message, None);
    assert_eq!(reply.notice.as_deref(), Some("Found 3 applications"));
    assert_eq!(
        cached_ids(&gadget),
        [
            "/Applications/Two.app",
            "/Applications/Three.app",
            "/Applications/Four.app"
        ]
    );
    assert_eq!(cached_icon_paths(&gadget).len(), 3);
    assert_eq!(files_below(dir.path()).len(), 3, "the icon of One is gone");
}

#[test]
fn the_search_lists_what_a_rescan_found() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) =
        ScriptedDiscovery::new(vec![Ok(vec![app("One")]), Ok(vec![app("One"), app("New")])]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");

    rescan(&gadget);
    let titles: Vec<String> = gadget
        .entries()
        .iter()
        .map(|entry| entry.title.clone())
        .collect();

    assert_eq!(titles, ["One", "New"]);
}

#[test]
fn a_rescan_of_one_application_says_application() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![Ok(vec![app("One")])]);
    let gadget = gadget_with(dir.path(), discovery);

    assert_eq!(
        rescan(&gadget).notice.as_deref(),
        Some("Found 1 application")
    );
}

#[test]
fn a_rescan_that_finds_nothing_says_so() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![Ok(vec![])]);
    let gadget = gadget_with(dir.path(), discovery);

    assert_eq!(
        rescan(&gadget).notice.as_deref(),
        Some("Found no applications")
    );
}

#[test]
fn a_rescan_runs_inside_the_refresh_interval() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![Ok(vec![app("One")]), Ok(vec![])]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");
    assert!(
        gadget.maybe_trigger_background_refresh().is_none(),
        "the interval holds the searches off"
    );

    rescan(&gadget);

    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_rescan_runs_inside_the_retry_window_of_a_failed_refresh() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) =
        ScriptedDiscovery::new(vec![failure(), Ok(vec![app("One"), app("Two")])]);
    let gadget = gadget_with(dir.path(), discovery);
    trigger_and_join(&gadget);
    assert!(
        gadget.maybe_trigger_background_refresh().is_none(),
        "the back-off holds the searches off"
    );

    let reply = rescan(&gadget);

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(reply.notice.as_deref(), Some("Found 2 applications"));
}

#[test]
fn a_successful_rescan_restarts_the_refresh_interval() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![Ok(vec![app("One")])]);
    let gadget = gadget_with(dir.path(), discovery);

    let before = now_unix_seconds();
    rescan(&gadget);
    let after = now_unix_seconds();

    let last = gadget.last_refresh_unix_seconds.load(Ordering::SeqCst);
    assert!(
        (before..=after).contains(&last),
        "last_refresh_unix_seconds {last} outside [{before}, {after}]"
    );
    assert!(gadget.maybe_trigger_background_refresh().is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failed_rescan_keeps_the_list_and_the_icons_and_says_why() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedDiscovery::new(vec![Ok(vec![app("One"), app("Two")]), failure()]);
    let gadget = gadget_with(dir.path(), discovery);
    gadget.enable().expect("discovery succeeds");
    let ids = cached_ids(&gadget);
    let icons = cached_icon_paths(&gadget);

    let reply = rescan(&gadget);

    assert_eq!(
        reply.message.as_deref(),
        Some(
            "Could not rescan the applications: run the application discovery: \
             list the installed applications: discovery failed"
        )
    );
    assert_eq!(reply.notice, None);
    assert_eq!(cached_ids(&gadget), ids);
    assert_eq!(cached_icon_paths(&gadget), icons);
    assert_eq!(files_below(dir.path()).len(), 2);
}

#[test]
fn a_failed_rescan_holds_the_searches_off_for_the_retry_interval() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![failure()]);
    let gadget = gadget_with(dir.path(), discovery);

    rescan(&gadget);

    assert!(
        gadget.maybe_trigger_background_refresh().is_none(),
        "a search right after a failed rescan spawned a refresh"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn an_unknown_settings_action_is_an_error() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![]);
    let gadget = gadget_with(dir.path(), discovery);

    let error = gadget
        .settings_action("clear-history", None)
        .expect_err("the page has no such action");

    assert_eq!(
        format!("{error:#}"),
        "the app launcher settings page has no action \"clear-history\""
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_rescan_during_a_background_refresh_runs_after_it() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) =
        ScriptedDiscovery::new(vec![Ok(vec![app("One")]), Ok(vec![app("One"), app("Two")])]);
    let most_at_once = discovery.most_at_once();
    let (discovery, started) = discovery.announcing_calls();
    let (discovery, release) = discovery.held_until_released();
    let gadget = gadget_with(dir.path(), discovery);
    let refresh = gadget
        .maybe_trigger_background_refresh()
        .expect("the first search starts a refresh");
    started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the refresh reached discover");

    let (rescan_waited, reply) = thread::scope(|scope| {
        let rescan = scope.spawn(|| rescan(&gadget));
        let waited = started.recv_timeout(NO_CALL_WINDOW).is_err();
        // Both releases go out whatever the rescan did, so a rescan that
        // did not wait ends too and the scope does not hang.
        release.send(()).expect("the refresh is waiting");
        release.send(()).expect("the rescan is waiting");
        (waited, rescan.join().expect("the rescan does not panic"))
    });
    refresh.join().expect("refresh thread does not panic");

    assert!(rescan_waited, "the rescan discovered beside the refresh");
    assert_eq!(most_at_once.load(Ordering::SeqCst), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "the rescan ran after it");
    assert_eq!(reply.notice.as_deref(), Some("Found 2 applications"));
    assert_eq!(
        cached_ids(&gadget),
        ["/Applications/One.app", "/Applications/Two.app"]
    );
}

#[test]
fn a_rescan_during_the_start_runs_after_the_starts_discovery() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) =
        ScriptedDiscovery::new(vec![Ok(vec![app("One")]), Ok(vec![app("One"), app("Two")])]);
    let most_at_once = discovery.most_at_once();
    let (discovery, started) = discovery.announcing_calls();
    let (discovery, release) = discovery.held_until_released();
    let gadget = gadget_with(dir.path(), discovery);

    let (rescan_waited, reply) = thread::scope(|scope| {
        let start = scope.spawn(|| gadget.enable());
        started
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the start reached discover");
        let rescan = scope.spawn(|| rescan(&gadget));
        let waited = started.recv_timeout(NO_CALL_WINDOW).is_err();
        release.send(()).expect("the start is waiting");
        release.send(()).expect("the rescan is waiting");
        start
            .join()
            .expect("the start does not panic")
            .expect("the start succeeds");
        (waited, rescan.join().expect("the rescan does not panic"))
    });

    assert!(rescan_waited, "the rescan discovered beside the start");
    assert_eq!(most_at_once.load(Ordering::SeqCst), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(reply.notice.as_deref(), Some("Found 2 applications"));
    assert_eq!(
        cached_ids(&gadget),
        ["/Applications/One.app", "/Applications/Two.app"]
    );
}

#[test]
fn a_search_during_a_rescan_starts_no_refresh() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, calls) = ScriptedDiscovery::new(vec![Ok(vec![app("One")])]);
    let (discovery, started) = discovery.announcing_calls();
    let (discovery, release) = discovery.held_until_released();
    let gadget = gadget_with(dir.path(), discovery);

    let search_spawned = thread::scope(|scope| {
        let rescan = scope.spawn(|| rescan(&gadget));
        started
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the rescan reached discover");
        let search = gadget.maybe_trigger_background_refresh();
        release.send(()).expect("the rescan is waiting");
        let spawned = search.is_some();
        if let Some(refresh) = search {
            release.send(()).expect("the refresh is waiting");
            refresh.join().expect("refresh thread does not panic");
        }
        rescan.join().expect("the rescan does not panic");
        spawned
    });

    assert!(
        !search_spawned,
        "a search during a rescan spawned a refresh"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_panicking_rescan_releases_the_refresh_flag() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let gadget = AppLauncherGadget::new(caps_with_icons_in(dir.path()), PanickingDiscovery);

    let outcome = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        gadget.settings_action("rescan", None)
    }));

    assert!(outcome.is_err(), "the rescan did not panic");
    assert!(
        !a_discovery_runs(&gadget),
        "the refresh flag stays set after a panic"
    );
}

/// Every app's icon is `icon`, drawn from `theme`.
struct ThemedIcons {
    icon: crate::ports::icon::SystemIcon,
    theme: Option<String>,
}

impl InstalledApps for ThemedIcons {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<crate::ports::icon::SystemIcon>, InstalledAppsError> {
        Ok(Some(self.icon.clone()))
    }

    fn icon_theme(&self) -> Option<String> {
        self.theme.clone()
    }

    fn launch(&self, _app_id: &str, _limit: &OpenLimit) -> Result<(), InstalledAppsError> {
        Ok(())
    }
}

#[test]
fn an_app_with_a_template_icon_shows_its_svg_and_caches_nothing() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let cache = IconCache::new(dir.path().to_path_buf());
    let svg = PathBuf::from("/usr/share/icons/Adwaita/symbolic/apps/terminal-symbolic.svg");
    let discovery = ThemedIcons {
        icon: crate::ports::icon::SystemIcon::TemplateIcon(svg.clone()),
        theme: Some("Adwaita".to_owned()),
    };
    let mut apps = [app("Terminal")];

    extract_icons(&cache, &discovery, &mut apps);

    assert_eq!(
        apps[0].icon_path.as_deref(),
        Some(torchsnap_gadget_services::images::icons::template_icon_url(&svg).as_str())
    );
    assert!(files_below(dir.path()).is_empty());
}

#[test]
fn another_icon_theme_draws_the_icons_again_under_other_keys() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let cache = IconCache::new(dir.path().to_path_buf());
    let in_theme = |theme: &str| ThemedIcons {
        icon: crate::ports::icon::SystemIcon::Picture(image::DynamicImage::new_rgba8(16, 16)),
        theme: Some(theme.to_owned()),
    };

    let adwaita = extract_icons(&cache, &in_theme("Adwaita"), &mut [app("Files")]);
    let papirus = extract_icons(&cache, &in_theme("Papirus"), &mut [app("Files")]);

    assert!(adwaita.is_disjoint(&papirus));
    assert_eq!(files_below(dir.path()).len(), 2);
}
