// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::platform::settings_discovery::SettingsDiscoveryError;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply;
use torchsnap_gadget_services::host_api::host::HostError;

use torchsnap_gadget_services::caps::OpenerCap;
use torchsnap_gadget_services::host_api::commands::types::Action;

#[test]
fn pane_opens_on_enter() {
    let actions = pane_actions("com.apple.Wi-Fi-Settings.extension");
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Open",
            Command::OpenPane("com.apple.Wi-Fi-Settings.extension".into())
        ))
    );
    assert_eq!(actions.iter().count(), 1);
}

/// Discovery stand-in: every pane opens as `fake:<id>` unless it
/// is told to fail.
struct FakeDiscovery {
    opens: bool,
}

impl SettingsDiscovery for FakeDiscovery {
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _source: &std::path::Path,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, SettingsDiscoveryError> {
        Ok(None)
    }

    fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
        if self.opens {
            Ok(format!("fake:{pane_id}"))
        } else {
            Err(SettingsDiscoveryError::PaneUrl(
                format!("cannot open {pane_id}").into(),
            ))
        }
    }
}

/// A gadget whose opener records the URLs it is asked to open.
fn gadget_with(discovery: FakeDiscovery) -> (SystemPreferencesGadget, Arc<Mutex<Vec<String>>>) {
    let opened = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&opened);
    let opener = OpenerCap::from_closures(
        OpenerPermissionsDef {
            schemes: vec!["*".into()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(
            move |url: &str, _: &torchsnap_gadget_services::host_api::host::OpenLimit| {
                recorder
                    .lock()
                    .expect("recorder not poisoned")
                    .push(url.to_string());
                Ok(())
            },
        ),
        Box::new(|_, _| Err(HostError::OpenPath("open_path unused".into()))),
        Box::new(|_, _| Err(HostError::RevealPath("reveal_path unused".into()))),
    );
    let caps = ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    };
    (
        SystemPreferencesGadget::new(Arc::new(caps), discovery),
        opened,
    )
}

#[test]
fn executing_opens_the_url_the_platform_names() {
    let (gadget, opened) = gadget_with(FakeDiscovery { opens: true });

    let outcome = gadget
        .execute(Command::OpenPane("network".into()))
        .expect("the pane opens");

    assert_eq!(outcome, NativeOutcome::dismiss());
    assert_eq!(
        *opened.lock().expect("recorder not poisoned"),
        ["fake:network"]
    );
}

#[test]
fn a_pane_waits_for_the_system_at_most_open_wait() {
    let limits = Arc::new(Mutex::new(Vec::new()));
    let keep = Arc::clone(&limits);
    let opener = OpenerCap::from_closures(
        OpenerPermissionsDef {
            schemes: vec!["*".into()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(move |_: &str, limit: &OpenLimit| {
            keep.lock()
                .expect("the limits are not poisoned")
                .push(limit.clone());
            Ok(())
        }),
        Box::new(|_, _| Err(HostError::OpenPath("open_path unused".into()))),
        Box::new(|_, _| Err(HostError::RevealPath("reveal_path unused".into()))),
    );
    let caps = ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    };
    let gadget = SystemPreferencesGadget::new(Arc::new(caps), FakeDiscovery { opens: true });

    let before = Instant::now();
    gadget
        .execute(Command::OpenPane("network".into()))
        .expect("the pane opens");
    let after = Instant::now();

    let limits = limits.lock().expect("the limits are not poisoned");
    assert_eq!(limits.len(), 1, "one open reached the opener");
    assert!(limits[0].cancel.is_none(), "nothing cancels the open");
    let deadline = limits[0].deadline.expect("the open has a deadline");
    assert!(
        before + OPEN_TIMEOUT <= deadline && deadline <= after + OPEN_TIMEOUT,
        "the deadline is OPEN_TIMEOUT after the call"
    );
}

#[test]
fn a_pane_the_platform_cannot_open_fails_without_opening_anything() {
    let (gadget, opened) = gadget_with(FakeDiscovery { opens: false });

    let error = gadget
        .execute(Command::OpenPane("network".into()))
        .expect_err("the platform refuses the pane");

    assert!(format!("{error:#}").contains("cannot open network"));
    assert!(opened.lock().expect("recorder not poisoned").is_empty());
}

#[test]
fn a_refused_open_names_the_step_and_shows_what_the_host_reported() {
    let opener = OpenerCap::from_closures(
        OpenerPermissionsDef {
            schemes: vec!["*".into()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(|_, _| Err(HostError::OpenUrl("no handler".into()))),
        Box::new(|_, _| Ok(())),
        Box::new(|_, _| Ok(())),
    );
    let caps = ProvisionedCaps {
        opener: Some(Arc::new(opener)),
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    };
    let gadget = SystemPreferencesGadget::new(Arc::new(caps), FakeDiscovery { opens: true });

    let error = gadget
        .execute(Command::OpenPane("network".into()))
        .expect_err("the opener refuses");

    assert_eq!(
        format!("{error:#}"),
        "open settings pane: backend failure: no handler"
    );
}

// =========================================================
// Rescan from the settings page
// =========================================================

/// How long a test waits for a discovery to announce a call before it
/// fails, so a call that never comes fails the test and does not hang
/// the suite.
const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a test watches for a call that must wait not to reach
/// `discover`. A call that does not wait reaches it at once.
const NO_CALL_WINDOW: Duration = Duration::from_millis(300);

type PaneScript = Vec<Result<Vec<SettingsPane>, SettingsDiscoveryError>>;

/// Where a held call announces itself, and what releases it.
type Hold = (Mutex<Sender<()>>, Mutex<Receiver<()>>);

/// Answers `discover` from a script, one entry per call; an empty
/// script fails every call. With `hold` each call announces itself and
/// waits for the test to release it.
struct ScriptedPanes {
    script: Mutex<VecDeque<Result<Vec<SettingsPane>, SettingsDiscoveryError>>>,
    calls: Arc<AtomicUsize>,
    in_flight: AtomicUsize,
    most_at_once: Arc<AtomicUsize>,
    hold: Option<Hold>,
}

/// What a test reads of a [`ScriptedPanes`] after the gadget took it.
struct PaneProbe {
    calls: Arc<AtomicUsize>,
    most_at_once: Arc<AtomicUsize>,
}

impl ScriptedPanes {
    fn new(script: PaneScript) -> (Self, PaneProbe) {
        let probe = PaneProbe {
            calls: Arc::new(AtomicUsize::new(0)),
            most_at_once: Arc::new(AtomicUsize::new(0)),
        };
        let discovery = Self {
            script: Mutex::new(script.into()),
            calls: Arc::clone(&probe.calls),
            in_flight: AtomicUsize::new(0),
            most_at_once: Arc::clone(&probe.most_at_once),
            hold: None,
        };
        (discovery, probe)
    }

    /// Announce every call on the returned receiver and hold it until the
    /// returned sender sends.
    fn held(mut self) -> (Self, Receiver<()>, Sender<()>) {
        let (started_tx, started_rx) = channel();
        let (release_tx, release_rx) = channel();
        self.hold = Some((Mutex::new(started_tx), Mutex::new(release_rx)));
        (self, started_rx, release_tx)
    }
}

impl SettingsDiscovery for ScriptedPanes {
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now_in_flight = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_at_once.fetch_max(now_in_flight, Ordering::SeqCst);
        if let Some((started, release)) = &self.hold {
            torchsnap_base::best_effort::discard(
                started.lock().expect("sender lock").send(()),
                "the receiver may be gone",
            );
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
            .unwrap_or_else(|| Err(SettingsDiscoveryError::Scan("script exhausted".into())))
    }

    fn icon(
        &self,
        _source: &std::path::Path,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, SettingsDiscoveryError> {
        Ok(Some(crate::platform::icon::SystemIcon::Picture(
            image::DynamicImage::new_rgba8(16, 16),
        )))
    }

    fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
        Ok(format!("fake:{pane_id}"))
    }
}

fn pane(name: &str) -> SettingsPane {
    SettingsPane {
        id: format!("com.apple.{name}-Settings.extension"),
        name: name.to_owned(),
        icon_source: PathBuf::from(format!("/System/{name}.appex")),
        icon_path: None,
    }
}

fn scan_failure() -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
    Err(SettingsDiscoveryError::Scan("extensions unreadable".into()))
}

fn gadget_over(icon_dir: &std::path::Path, discovery: ScriptedPanes) -> SystemPreferencesGadget {
    let caps = ProvisionedCaps {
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
    };
    SystemPreferencesGadget::new(Arc::new(caps), discovery)
}

fn titles(gadget: &SystemPreferencesGadget) -> Vec<String> {
    gadget
        .entries()
        .into_iter()
        .map(|entry| entry.title)
        .collect()
}

fn rescan(gadget: &SystemPreferencesGadget) -> SettingsActionReply {
    gadget
        .settings_action("rescan")
        .expect("the page's action answers")
}

#[test]
fn the_page_holds_one_rescan_button_without_a_confirmation() {
    use torchsnap_base::settings::page::{ActionStyle, GadgetNamespace, Item};

    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedPanes::new(vec![]);
    let page = gadget_over(dir.path(), discovery)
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
    assert!(description.is_some(), "the row says what the rescan does");
}

#[test]
fn a_rescan_runs_the_discovery_again_and_reports_the_count() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, probe) = ScriptedPanes::new(vec![
        Ok(vec![pane("Wi-Fi"), pane("Sound")]),
        Ok(vec![pane("Wi-Fi"), pane("Sound"), pane("Displays")]),
    ]);
    let gadget = gadget_over(dir.path(), discovery);
    gadget.enable().expect("the start succeeds");

    let reply = rescan(&gadget);

    assert_eq!(probe.calls.load(Ordering::SeqCst), 2);
    assert_eq!(reply.message, None);
    assert_eq!(reply.notice.as_deref(), Some("Found 3 settings panes"));
    assert_eq!(titles(&gadget), ["Wi-Fi", "Sound", "Displays"]);
}

#[test]
fn a_rescan_draws_the_icons_of_the_panes_it_found_and_drops_the_others() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedPanes::new(vec![
        Ok(vec![pane("Wi-Fi"), pane("Sound")]),
        Ok(vec![pane("Displays")]),
    ]);
    let gadget = gadget_over(dir.path(), discovery);
    gadget.enable().expect("the start succeeds");

    rescan(&gadget);

    let icons: Vec<_> = gadget
        .cache
        .read()
        .expect("settings cache not poisoned")
        .iter()
        .map(|pane| pane.icon_path.clone())
        .collect();
    assert_eq!(icons.len(), 1);
    let icon = icons[0].as_deref().expect("the pane has its icon");
    assert!(std::path::Path::new(icon).exists());
    assert_eq!(
        files_below(dir.path()).len(),
        1,
        "the icons of the panes that went are gone"
    );
}

/// Every file below `dir`, recursively.
fn files_below(dir: &std::path::Path) -> Vec<PathBuf> {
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

#[test]
fn a_rescan_of_one_pane_says_pane() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedPanes::new(vec![Ok(vec![pane("Sound")])]);
    let gadget = gadget_over(dir.path(), discovery);

    assert_eq!(
        rescan(&gadget).notice.as_deref(),
        Some("Found 1 settings pane")
    );
}

#[test]
fn a_rescan_that_finds_nothing_says_so() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedPanes::new(vec![Ok(vec![])]);
    let gadget = gadget_over(dir.path(), discovery);

    assert_eq!(
        rescan(&gadget).notice.as_deref(),
        Some("Found no settings panes")
    );
}

#[test]
fn a_failed_rescan_keeps_the_panes_and_says_why() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, _) = ScriptedPanes::new(vec![Ok(vec![pane("Sound")]), scan_failure()]);
    let gadget = gadget_over(dir.path(), discovery);
    gadget.enable().expect("the start succeeds");

    let reply = rescan(&gadget);

    assert_eq!(
        reply.message.as_deref(),
        Some(
            "Could not rescan the settings panes: run the settings pane discovery: \
             list the settings panes: extensions unreadable"
        )
    );
    assert_eq!(reply.notice, None);
    assert_eq!(titles(&gadget), ["Sound"]);
}

#[test]
fn an_unknown_settings_action_is_an_error() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, probe) = ScriptedPanes::new(vec![]);
    let gadget = gadget_over(dir.path(), discovery);

    let error = gadget
        .settings_action("clear-history")
        .expect_err("the page has no such action");

    assert_eq!(
        format!("{error:#}"),
        "the system settings page has no action \"clear-history\""
    );
    assert_eq!(probe.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_rescan_during_the_start_runs_after_the_starts_discovery() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let (discovery, probe) = ScriptedPanes::new(vec![
        Ok(vec![pane("Sound")]),
        Ok(vec![pane("Sound"), pane("Displays")]),
    ]);
    let (discovery, started, release) = discovery.held();
    let gadget = gadget_over(dir.path(), discovery);

    let (rescan_waited, reply) = thread::scope(|scope| {
        let start = scope.spawn(|| gadget.enable());
        started
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the start reached discover");
        let rescan = scope.spawn(|| rescan(&gadget));
        let waited = started.recv_timeout(NO_CALL_WINDOW).is_err();
        // Both releases go out whatever the rescan did, so a rescan that
        // did not wait ends too and the scope does not hang.
        release.send(()).expect("the start is waiting");
        release.send(()).expect("the rescan is waiting");
        start
            .join()
            .expect("the start does not panic")
            .expect("the start succeeds");
        (waited, rescan.join().expect("the rescan does not panic"))
    });

    assert!(rescan_waited, "the rescan discovered beside the start");
    assert_eq!(probe.most_at_once.load(Ordering::SeqCst), 1);
    assert_eq!(probe.calls.load(Ordering::SeqCst), 2);
    assert_eq!(reply.notice.as_deref(), Some("Found 2 settings panes"));
    assert_eq!(titles(&gadget), ["Sound", "Displays"]);
}

/// A discovery whose first call panics, as a bug in a platform backend
/// would, and whose later calls find one pane.
struct PanicsOnce {
    panicked: std::sync::atomic::AtomicBool,
}

impl SettingsDiscovery for PanicsOnce {
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
        if !self.panicked.swap(true, Ordering::SeqCst) {
            panic!("discovery panics on purpose");
        }
        Ok(vec![pane("Sound")])
    }

    fn icon(
        &self,
        _source: &std::path::Path,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, SettingsDiscoveryError> {
        Ok(None)
    }

    fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
        Ok(format!("fake:{pane_id}"))
    }
}

#[test]
fn a_rescan_after_a_panicking_discovery_still_runs() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let caps = ProvisionedCaps {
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
    };
    let gadget = SystemPreferencesGadget::new(
        Arc::new(caps),
        PanicsOnce {
            panicked: std::sync::atomic::AtomicBool::new(false),
        },
    );
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        gadget.settings_action("rescan")
    }));
    assert!(first.is_err(), "the first discovery did not panic");

    assert_eq!(
        rescan(&gadget).notice.as_deref(),
        Some("Found 1 settings pane")
    );
}

/// Every pane's icon is the template icon `svg`.
struct TemplatePanes {
    svg: PathBuf,
}

impl SettingsDiscovery for TemplatePanes {
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _source: &std::path::Path,
    ) -> Result<Option<crate::platform::icon::SystemIcon>, SettingsDiscoveryError> {
        Ok(Some(crate::platform::icon::SystemIcon::TemplateIcon(
            self.svg.clone(),
        )))
    }

    fn icon_theme(&self) -> Option<String> {
        Some("Adwaita".to_owned())
    }

    fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
        Ok(format!("fake:{pane_id}"))
    }
}

#[test]
fn a_pane_with_a_template_icon_shows_its_svg() {
    let dir = tempfile::tempdir().expect("temporary directory can be created");
    let cache = IconCache::new(dir.path().to_path_buf());
    let svg = PathBuf::from("/usr/share/icons/Adwaita/symbolic/devices/display-symbolic.svg");
    let mut panes = [pane("Displays")];

    let keys = cache_pane_icons(&cache, &TemplatePanes { svg: svg.clone() }, &mut panes);

    assert_eq!(
        panes[0].icon_path.as_deref(),
        Some(torchsnap_gadget_services::images::icons::template_icon_url(&svg).as_str())
    );
    assert_eq!(
        keys,
        HashSet::from([crate::platform::icon::icon_key(
            &panes[0].id,
            Some("Adwaita")
        )])
    );
}
