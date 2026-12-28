// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{LazyLock, Mutex};
use torchsnap_gadget_manifest::permissions::{FsPermissionsDef, OpenerPermissionsDef};
use torchsnap_gadget_manifest::test_support::{entry as address, gid};

use super::tests::{MockGadget, scored_entry};
use super::*;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{Durability, FileSettingsStore};
use torchsnap_gadget_services::caps::CapRequest;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, WriteMarks};
use torchsnap_gadget_services::host_api::commands::types::{
    Action, CatalogEntry, EntryActions, InlineAnswer, InlineOffer, NativeOutcome, ViewRequest,
};
use torchsnap_gadget_services::host_api::gadget_contract::{ErasedSearch, GadgetShortcut};
use torchsnap_gadget_services::host_api::host::testing::{PickBehaviour, RecordingHost};

/// A gadget that declares one shortcut and answers its press with a
/// fixed `NativeOutcome`.
struct ShortcutGadget {
    id: GadgetId,
    on_press: Mutex<Option<NativeOutcome>>,
}

impl ErasedSearch for ShortcutGadget {
    fn search(&self, _query: &str, _matched_prefix: Option<&str>) -> Option<GadgetResponse> {
        None
    }

    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for ShortcutGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        vec![GadgetShortcut {
            id: "open".into(),
            label: "Open the thing".into(),
            default_shortcut: "Alt+T".into(),
            settings_key: "openShortcut".into(),
        }]
    }

    fn handle_shortcut(&self, _shortcut_id: &str) -> anyhow::Result<NativeOutcome> {
        self.on_press
            .lock()
            .expect("not poisoned")
            .take()
            .ok_or_else(|| anyhow::anyhow!("no answer configured"))
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    store: Arc<dyn SettingsStore>,
    services: Arc<RecordingHost>,
    host: GadgetHost,
}

fn fixture() -> Fixture {
    fixture_in(tempfile::tempdir().expect("tempdir"))
}

/// A fixture over `dir`: its `settings.json`, if a run left one, is
/// what the host reads.
fn fixture_in(dir: tempfile::TempDir) -> Fixture {
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    let notifier = SettingsNotifier::new();
    let frecency = Arc::new(
        FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens frecency"),
    );
    let services = Arc::new(RecordingHost::rooted_at(dir.path()));
    let host = GadgetHost::new(Arc::clone(&store), frecency);
    Fixture {
        _dir: dir,
        store,
        services,
        host,
    }
}

impl Fixture {
    fn services(&self) -> Arc<dyn HostServices> {
        Arc::clone(&self.services) as Arc<dyn HostServices>
    }

    fn add_gadget(&mut self, gadget: Arc<dyn Gadget>) {
        self.add_gadget_of_kind(gadget, GadgetSourceKind::Builtin);
    }

    fn add_gadget_of_kind(&mut self, gadget: Arc<dyn Gadget>, kind: GadgetSourceKind) {
        let (shortcut_signal, _unread) = mpsc::channel(1);
        self.host.slots.push(GadgetSlot::new(
            gadget,
            kind,
            SlotLinks {
                failures: Arc::new(EnableFailures::default()),
                crashes: Arc::new(CrashNotes::default()),
                problems: Arc::new(ProblemNotes::default()),
                status: Arc::new(StatusAnnouncer::default()),
                store: Arc::clone(&self.store),
                shortcut_signal,
                bundled_dev_ids: Arc::clone(&self.host.bundled_dev_ids),
                refresh: Arc::clone(&self.host.refresh),
            },
            Collector::new(false).log(),
        ));
    }

    fn context(&self) -> ProvisioningContext {
        let notifier = SettingsNotifier::new();
        ProvisioningContext {
            services: self.services(),
            store: Arc::clone(&self.store),
            frecency: Arc::clone(&self.host.frecency),
            icon_cache: Arc::new(IconCache::new(self._dir.path().join("icons"))),
            metadata_service: Arc::new(
                WebsiteMetadataService::new(self._dir.path().join("metadata"), &notifier, 30)
                    .expect("metadata service"),
            ),
            migration_limit: super::MIGRATION_TIMEOUT,
            command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
                std::env::temp_dir(),
            ),
        }
    }
}

// -------------------------------------------------------
// A registered gadget that crashes
// -------------------------------------------------------

/// A gadget that hands the crash hook the host installed to the test
/// and reports each `enable()`.
struct CrashingGadget {
    hook: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    >,
    notes: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>>,
    >,
    enables: Arc<std::sync::atomic::AtomicUsize>,
    enabled: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
}

/// What the test keeps of a [`CrashingGadget`] the host owns.
struct CrashingProbe {
    hook: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    >,
    notes: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>>,
    >,
    enables: Arc<std::sync::atomic::AtomicUsize>,
    enabled: std::sync::mpsc::Receiver<()>,
}

fn crashing_gadget() -> (CrashingGadget, CrashingProbe) {
    let hook = Arc::new(std::sync::Mutex::new(None));
    let notes = Arc::new(std::sync::Mutex::new(None));
    let enables = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (enabled_tx, enabled_rx) = std::sync::mpsc::channel();
    (
        CrashingGadget {
            hook: Arc::clone(&hook),
            notes: Arc::clone(&notes),
            enables: Arc::clone(&enables),
            enabled: std::sync::Mutex::new(enabled_tx),
        },
        CrashingProbe {
            hook,
            notes,
            enables,
            enabled: enabled_rx,
        },
    )
}

impl CrashingProbe {
    /// Call the hook the host installed, as the gadget does when it
    /// crashed.
    fn crash(&self, cause: &str) -> bool {
        let hook = self
            .hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook(cause.to_string(), None)
    }

    fn enables(&self) -> usize {
        self.enables.load(Ordering::SeqCst)
    }
}

impl ErasedSearch for CrashingGadget {
    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for CrashingGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("crasher"));
        &ID
    }

    fn enable(&self) -> anyhow::Result<()> {
        self.enables.fetch_add(1, Ordering::SeqCst);
        torchsnap_base::best_effort::discard(
            self.enabled.lock().expect("not poisoned").send(()),
            "a test that does not wait for the start drops the receiver",
        );
        Ok(())
    }

    fn set_crash_hook(
        &self,
        hook: torchsnap_gadget_services::host_api::gadget_contract::CrashHook,
    ) {
        *self.hook.lock().expect("not poisoned") = Some(hook);
    }

    fn set_host_notes(&self, notes: torchsnap_gadget_services::host_api::gadget_status::HostNotes) {
        *self.notes.lock().expect("not poisoned") = Some(notes);
    }
}

/// Registers a [`CrashingGadget`] on the host of `fixture`.
fn register_crasher(fixture: &mut Fixture) -> CrashingProbe {
    let (gadget, probe) = crashing_gadget();
    fixture
        .host
        .register_with_caps(
            &gid("crasher"),
            vec![],
            &fixture.context(),
            None,
            move |_caps| Ok(gadget),
            GadgetSourceKind::Builtin,
        )
        .expect("registers");
    probe
}

#[test]
fn every_gadget_gets_a_handle_for_the_hosts_notes_about_it() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    let notes = probe
        .notes
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host handed the gadget its notes");

    notes.set(
        torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall,
        "Its calls are slow",
    );
    let shown: Vec<String> = fixture
        .host
        .host_notes()
        .remove("crasher")
        .unwrap_or_default()
        .into_iter()
        .map(|note| note.text)
        .collect();
    assert_eq!(shown, ["Its calls are slow"]);
}

#[test]
fn a_registered_gadget_that_crashes_is_off_in_the_store_and_noted_by_the_host() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));

    assert!(probe.crash("wasm trap: unreachable"));

    assert_eq!(
        fixture.host.crashes().get("crasher").map(String::as_str),
        Some("wasm trap: unreachable")
    );
    assert_eq!(
        fixture.store.get("enabled.crasher"),
        Some(serde_json::json!(false))
    );
    assert!(fixture.host.enable_failures().is_empty());
}

/// A gadget that claims the prefix `!`, reports that its `enable()`
/// began, and ends it only when the test releases it.
struct GatedStart {
    id: GadgetId,
    entered: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl ErasedSearch for GatedStart {
    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for GatedStart {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["!".to_owned()])
    }

    fn enable(&self) -> anyhow::Result<()> {
        torchsnap_base::best_effort::discard(
            self.entered.lock().expect("not poisoned").send(()),
            "the test listens until both gadgets began",
        );
        self.release
            .lock()
            .expect("not poisoned")
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the test releases the start");
        Ok(())
    }
}

#[test]
fn at_launch_the_gadget_loaded_first_owns_a_shared_prefix_whichever_start_ends_first() {
    let mut fixture = fixture();
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let mut releases = Vec::new();
    for id in ["first", "second"] {
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        releases.push(release_tx);
        fixture.add_gadget(Arc::new(GatedStart {
            id: gid(id),
            entered: std::sync::Mutex::new(entered_tx.clone()),
            release: std::sync::Mutex::new(release_rx),
        }));
    }
    let (started_tx, started) = std::sync::mpsc::channel();
    for slot in &fixture.host.slots {
        let started_tx = started_tx.clone();
        slot.status.set_on_change(move || {
            torchsnap_base::best_effort::discard(started_tx.send(()), "the test listens");
        });
    }
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.start_gadgets();
    let wait = std::time::Duration::from_secs(10);
    for _ in 0..2 {
        entered.recv_timeout(wait).expect("both starts began");
    }

    // The second gadget's start ends first.
    releases[1].send(()).expect("the start waits");
    started.recv_timeout(wait).expect("the second one runs");
    releases[0].send(()).expect("the start waits");
    started.recv_timeout(wait).expect("the first one runs");

    let (owner, _) = find_prefix_match(&host.slots, "!x").expect("someone owns it");
    assert_eq!(owner.id(), "first");
    host.disable_all();
}

/// A host with a user gadget that started first and a development
/// gadget called `app-torchsnap-calculator` that started second, both claiming `=`,
/// with `listed` as the ids of `gadgets/bundled.toml`.
fn host_where_a_user_gadget_started_before_the_calculator(listed: &[&str]) -> GadgetHost {
    let mut fixture = fixture();
    fixture.add_gadget_of_kind(
        Arc::new(MockGadget::new("early").with_prefixes(&["="])),
        GadgetSourceKind::User,
    );
    fixture.add_gadget_of_kind(
        Arc::new(MockGadget::new("app-torchsnap-calculator").with_prefixes(&["="])),
        GadgetSourceKind::Dev,
    );
    fixture.host.slots[0].start_order.store(1, Ordering::SeqCst);
    fixture.host.slots[1].start_order.store(2, Ordering::SeqCst);
    fixture
        .host
        .set_bundled_dev_ids(listed.iter().map(|id| gid(id)).collect());
    fixture.host
}

#[test]
fn a_listed_development_gadget_keeps_its_prefix_against_a_user_gadget_that_started_first() {
    let host =
        host_where_a_user_gadget_started_before_the_calculator(&["app-torchsnap-calculator"]);

    let (owner, _) = find_prefix_match(&host.slots, "=1").expect("someone owns it");

    assert_eq!(owner.id(), "app-torchsnap-calculator");
    assert_eq!(
        host.prefixes(&gid("early"))
            .into_iter()
            .map(|claim| (claim.prefix, claim.lost_to))
            .collect::<Vec<_>>(),
        [("=".to_owned(), Some(gid("app-torchsnap-calculator")))]
    );
}

#[test]
fn an_unlisted_development_gadget_loses_a_prefix_to_the_gadget_that_started_first() {
    let host = host_where_a_user_gadget_started_before_the_calculator(&[]);

    let (owner, _) = find_prefix_match(&host.slots, "=1").expect("someone owns it");

    assert_eq!(owner.id(), "early");
}

/// Runs `start` of a host over `fixture` the way the app does and
/// returns the host.
fn started(mut fixture: Fixture) -> Arc<GadgetHost> {
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.start_gadgets();
    host
}

#[test]
fn a_gadget_that_crashed_stays_off_when_the_host_starts_again() {
    let mut first = fixture();
    let crashed = register_crasher(&mut first);
    first.store.set("enabled.crasher", serde_json::json!(true));
    assert!(crashed.crash("wasm trap: unreachable"));

    // The next run reads the settings file the crash saved.
    let Fixture {
        _dir, host, store, ..
    } = first;
    drop((host, store));
    let mut second = fixture_in(_dir);
    let again = register_crasher(&mut second);
    let _host = started(second);

    assert_eq!(again.enables(), 0, "a gadget that is off is not started");
}

#[test]
fn a_gadget_that_is_on_starts_when_the_host_starts() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));
    let _host = started(fixture);

    probe
        .enabled
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the gadget did not start within 10 s");

    assert_eq!(probe.enables(), 1);
}

// -------------------------------------------------------
// Capabilities built from the services
// -------------------------------------------------------

#[test]
fn the_clipboard_cap_writes_through_the_services() {
    let fixture = fixture();
    let copied = vec![ClipContent::Text("copied".to_owned())];
    let concealed = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };

    let caps = GadgetHost::build_provisioned_caps(
        &gid("notes"),
        &[CapRequest::Clipboard],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");
    caps.clipboard
        .as_ref()
        .expect("clipboard cap")
        .write(copied.clone(), &concealed)
        .expect("writes");

    assert_eq!(
        *fixture.services.clipboard.lock().expect("not poisoned"),
        [(copied, concealed)]
    );
}

#[test]
fn a_clipboard_failure_carries_the_services_message() {
    let fixture = fixture();
    *fixture
        .services
        .clipboard_error
        .lock()
        .expect("not poisoned") = Some("pasteboard busy".to_string());
    let caps = GadgetHost::build_provisioned_caps(
        &gid("notes"),
        &[CapRequest::Clipboard],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");

    let error = caps
        .clipboard
        .as_ref()
        .expect("clipboard cap")
        .write(
            vec![ClipContent::Text("copied".to_owned())],
            &WriteMarks::default(),
        )
        .expect_err("the services refuse");

    assert!(error.guest_message().contains("pasteboard busy"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_filesystem_cap_shows_the_file_panel_of_the_services_when_pick_is_granted() {
    let fixture = fixture();
    fixture
        .services
        .pick_script
        .lock()
        .expect("not poisoned")
        .push_back(PickBehaviour::Cancel);
    let caps = GadgetHost::build_provisioned_caps(
        &gid("importer"),
        &[CapRequest::Filesystem {
            permissions: FsPermissionsDef {
                read: Vec::new(),
                pick: true,
            },
        }],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");

    let picked = caps
        .filesystem
        .as_ref()
        .expect("filesystem cap")
        .start_pick(vec!["txt".to_owned()])
        .expect("the panel opens")
        .await
        .expect("delivered")
        .expect("no error");

    assert!(picked.is_none(), "the user cancelled");
    assert_eq!(fixture.services.calls(), ["pick_file Choose"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_filesystem_cap_of_a_gadget_without_pick_shows_no_panel() {
    let fixture = fixture();
    let caps = GadgetHost::build_provisioned_caps(
        &gid("reader"),
        &[CapRequest::Filesystem {
            permissions: FsPermissionsDef {
                read: vec!["${home}/*.txt".to_owned()],
                pick: false,
            },
        }],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");

    let refused = caps
        .filesystem
        .as_ref()
        .expect("filesystem cap")
        .start_pick(vec!["txt".to_owned()])
        .expect_err("no pick grant");

    assert!(matches!(
        refused,
        torchsnap_gadget_services::caps::PickCapError::Denied
    ));
    assert!(fixture.services.calls().is_empty());
}

#[test]
fn the_opener_cap_opens_through_the_services_within_its_permissions() {
    let fixture = fixture();
    let caps = GadgetHost::build_provisioned_caps(
        &gid("links"),
        &[CapRequest::Opener {
            permissions: OpenerPermissionsDef {
                schemes: vec!["https".to_string()],
                open_path: false,
                reveal_path: true,
            },
        }],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");
    let opener = caps.opener.as_ref().expect("opener cap");

    opener
        .open_url(
            "https://torchsnap.app",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect("opens");
    opener
        .reveal_path(
            "/tmp/file",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect("reveals");
    assert!(
        opener
            .open_path(
                "/tmp/file",
                &torchsnap_gadget_services::host_api::host::OpenLimit::none()
            )
            .is_err()
    );
    assert!(
        opener
            .open_url(
                "ftp://example.test",
                &torchsnap_gadget_services::host_api::host::OpenLimit::none()
            )
            .is_err()
    );

    assert_eq!(
        fixture.services.calls(),
        vec!["open_url https://torchsnap.app", "reveal_path /tmp/file"]
    );
}

#[test]
fn the_opener_cap_refuses_a_relative_path_before_the_services_see_it() {
    let fixture = fixture();
    let caps = GadgetHost::build_provisioned_caps(
        &gid("links"),
        &[CapRequest::Opener {
            permissions: OpenerPermissionsDef {
                schemes: vec![],
                open_path: true,
                reveal_path: true,
            },
        }],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");
    let opener = caps.opener.as_ref().expect("opener cap");

    opener
        .open_path(
            "rel",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect_err("relative");
    opener
        .reveal_path(
            "rel",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect_err("relative");
    opener
        .reveal_path(
            "/tmp/file",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect("absolute");

    assert_eq!(fixture.services.calls(), vec!["reveal_path /tmp/file"]);
}

#[test]
fn sql_storage_opens_under_the_app_data_dir_of_the_services_and_not_before() {
    let fixture = fixture();

    let caps = GadgetHost::build_provisioned_caps(
        &gid("notes"),
        &[CapRequest::SqlStorage {
            config: torchsnap_gadget_services::caps::SqlStorageConfig {
                migrations: vec!["CREATE TABLE notes (id INTEGER PRIMARY KEY);".to_string()],
                max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
            },
        }],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");

    let database = fixture
        .services
        .app_data_dir()
        .expect("dir")
        .join("gadget-home/notes/sql/storage.sqlite3");
    assert!(
        !database.exists(),
        "provisioning opened {}",
        database.display()
    );
    let cap = caps.sql_storage.as_ref().expect("sql cap");
    assert_eq!(cap.db_path(), database);
    cap.open().expect("the database opens");
    assert!(database.exists(), "{}", database.display());
}

/// A turn-off or a quit cuts the migrations, so a long limit holds
/// nothing the user cannot stop, and a migration that rebuilds a large
/// database gets its time.
#[test]
fn the_migrations_of_a_gadget_get_five_minutes() {
    assert_eq!(
        super::MIGRATION_TIMEOUT,
        std::time::Duration::from_secs(300)
    );
}

#[test]
fn a_migration_that_never_ends_fails_the_open_with_the_time_limit_set_at_provisioning() {
    // On a thread of its own, so a migration that nothing stops fails
    // the test after ten seconds instead of hanging it.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let fixture = fixture();
        let context = ProvisioningContext {
            migration_limit: std::time::Duration::from_millis(200),
            ..fixture.context()
        };
        let caps = GadgetHost::build_provisioned_caps(
            &gid("notes"),
            &[CapRequest::SqlStorage {
                config: torchsnap_gadget_services::caps::SqlStorageConfig {
                    migrations: vec![
                        "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                            .to_string(),
                    ],
                    max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                },
            }],
            &context,
            None,
            &Collector::new(false).log(),
        )
        .expect("provisioning runs no migration");
        let result = caps
            .sql_storage
            .as_ref()
            .expect("sql cap")
            .open()
            .map(|_| ())
            .map_err(|error| format!("{error:#}"));
        torchsnap_base::best_effort::discard(
            sender.send(result),
            "the test gave up waiting and dropped the receiver",
        );
    });
    let result = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the migration ran past every bound");

    let error = result.expect_err("the migration never finishes");
    assert!(error.contains("ran past the call's time limit"), "{error}");
}

#[test]
fn the_settings_cap_reads_the_store_under_the_gadgets_namespace() {
    let fixture = fixture();
    fixture
        .store
        .set("gadgets.notes.fontSize", serde_json::json!(14));

    let caps = GadgetHost::build_provisioned_caps(
        &gid("notes"),
        &[CapRequest::Settings],
        &fixture.context(),
        None,
        &Collector::new(false).log(),
    )
    .expect("caps");

    assert_eq!(
        caps.settings
            .as_ref()
            .expect("settings cap")
            .get::<u32>("fontSize"),
        Some(14)
    );
}

// -------------------------------------------------------
// User stamps
// -------------------------------------------------------

/// A gadget that writes down the stamps its calls came with and keeps
/// the sink the host gave it.
struct StampGadget {
    seen: Arc<Mutex<Vec<String>>>,
    sink: SinkSlot,
}

impl ErasedSearch for StampGadget {
    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        self.seen
            .lock()
            .expect("not poisoned")
            .push("unstamped execute".into());
        Ok(NativeOutcome::none())
    }

    fn execute_stamped(
        &self,
        command: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        self.seen
            .lock()
            .expect("not poisoned")
            .push(format!("execute {command} {:?}", stamp.map(|s| s.value)));
        Ok(NativeOutcome::none())
    }
}

impl Gadget for StampGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("stamper"));
        &ID
    }

    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        vec![GadgetShortcut {
            id: "open".into(),
            label: "Open".into(),
            default_shortcut: "Alt+T".into(),
            settings_key: "openShortcut".into(),
        }]
    }

    fn handle_shortcut_stamped(
        &self,
        shortcut_id: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        self.seen.lock().expect("not poisoned").push(format!(
            "shortcut {shortcut_id} {:?}",
            stamp.map(|s| s.value)
        ));
        Ok(NativeOutcome::none())
    }

    fn settings_action_stamped(
        &self,
        item: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        self.seen.lock().expect("not poisoned").push(format!(
            "settings action {item} {:?}",
            stamp.map(|s| s.value)
        ));
        Ok(Default::default())
    }

    fn set_effect_sink(
        &self,
        sink: Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    ) {
        *self.sink.lock().expect("not poisoned") = Some(sink);
    }
}

/// Where a [`StampGadget`] keeps the sink the host gave it.
type SinkSlot = Arc<
    Mutex<Option<Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>>>,
>;

fn stamp_fixture() -> (Fixture, Arc<Mutex<Vec<String>>>, SinkSlot) {
    let mut fixture = fixture();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::new(Mutex::new(None));
    fixture.add_gadget(Arc::new(StampGadget {
        seen: Arc::clone(&seen),
        sink: Arc::clone(&sink),
    }));
    (fixture, seen, sink)
}

fn stamp_of(
    value: u64,
    age: std::time::Duration,
) -> torchsnap_gadget_services::host_api::user_stamp::UserStamp {
    torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value,
        user_event_at: std::time::Instant::now()
            .checked_sub(age)
            .expect("the clock has run for longer than the age"),
    }
}

#[test]
fn an_action_hands_the_stamp_of_its_key_press_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = EntryActions {
        primary: Some(Action::labeled("Do", "do-it".to_string())),
        ..EntryActions::new()
    };
    fixture
        .host
        .entry_store
        .insert(generation, &gid("stamper"), &[entry]);

    fixture
        .host
        .execute(
            &address("stamper", "e1"),
            Slot::Primary,
            Some(stamp_of(7, std::time::Duration::ZERO)),
            &*fixture.services,
        )
        .expect("executes");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["execute do-it Some(7)"]
    );
    fixture.host.disable_all();
}

#[test]
fn a_shortcut_press_asks_the_host_for_its_stamp_and_hands_it_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();
    *fixture.services.stamp.lock().expect("not poisoned") =
        Some(stamp_of(9, std::time::Duration::ZERO));
    fixture.host.register_all_shortcuts(&fixture.services());

    press(&fixture.services, "gadgets.stamper.openShortcut");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["shortcut open Some(9)"]
    );
}

#[test]
fn a_settings_action_hands_the_stamp_of_its_click_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();

    fixture
        .host
        .settings_action(
            &gid("stamper"),
            "sign-in",
            Some(stamp_of(7, std::time::Duration::ZERO)),
        )
        .expect("answers");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["settings action sign-in Some(7)"]
    );
}

#[test]
fn the_effects_of_a_background_call_reach_the_host_with_a_live_stamp() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let sink = sink
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(7, std::time::Duration::from_secs(1))),
        vec![Effect::Dismiss],
    );

    assert_eq!(
        fixture.services.calls().last().cloned(),
        Some("apply_gadget_effects stamper Some(7) [\"dismiss\"]".to_string())
    );
}

#[test]
fn a_stamp_older_than_its_lifetime_reaches_the_host_as_none() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let sink = sink
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(
            7,
            torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL
                + std::time::Duration::from_secs(1),
        )),
        vec![Effect::Dismiss, Effect::ShowMessage("late".into())],
    );

    assert!(
        !fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "an expired stamp honours neither dismiss nor show-message: {:?}",
        fixture.services.calls()
    );
}

#[test]
fn an_expired_stamp_still_lets_the_other_effects_through() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(
            7,
            torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL
                + std::time::Duration::from_secs(1),
        )),
        vec![
            Effect::ShowMessage("late".into()),
            Effect::OpenSettings,
            Effect::Dismiss,
        ],
    );

    assert_eq!(
        fixture.services.calls().last().cloned(),
        Some("apply_gadget_effects stamper None [\"open-settings\"]".to_string())
    );
}

#[test]
fn a_message_without_any_stamp_is_dropped_like_a_dismiss() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ShowMessage("lone".into())],
    );

    assert!(
        !fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "{:?}",
        fixture.services.calls()
    );
}

// -------------------------------------------------------
// Problems a gadget reports
// -------------------------------------------------------

/// The sink the host gave the gadget of [`stamp_fixture`], once the
/// host started.
fn started_sink(
    fixture: &mut Fixture,
    sink: &SinkSlot,
) -> Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink> {
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    sink.lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink")
}

#[test]
fn a_reported_problem_is_kept_for_settings_and_announced_and_goes_no_further() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("token expired".into())],
    );

    assert_eq!(
        fixture.host.problems().get("stamper").map(String::as_str),
        Some("token expired")
    );
    assert_eq!(
        fixture.services.calls().last().map(String::as_str),
        Some("emit GadgetStatusChanged"),
        "settings re-read the notes, and the launcher is not asked to do anything"
    );
}

#[test]
fn a_reported_problem_is_cleaned_and_cut_at_500_characters() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem(format!(
            "x\u{202e}y{}",
            "z".repeat(600)
        ))],
    );

    let kept = fixture.host.problems().remove("stamper").expect("kept");
    assert_eq!(kept.chars().count(), 500);
    assert!(kept.starts_with("xyz"), "{kept}");
}

#[test]
fn a_reported_problem_without_words_still_shows_a_text() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("  \n".into())],
    );

    assert_eq!(
        fixture.host.problems().get("stamper").map(String::as_str),
        Some("The gadget did not say what is wrong")
    );
}

/// How often the host told Settings that a gadget's status changed.
fn status_announcements(fixture: &Fixture) -> usize {
    fixture
        .services
        .calls()
        .iter()
        .filter(|call| *call == "emit GadgetStatusChanged")
        .count()
}

fn launcher_was_asked(fixture: &Fixture) -> bool {
    fixture
        .services
        .calls()
        .iter()
        .any(|call| call.starts_with("apply_gadget_effects"))
}

#[test]
fn a_cleared_problem_is_removed_and_announced_and_goes_no_further() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("token expired".into())],
    );
    let announced = status_announcements(&fixture);

    sink.apply(&gid("stamper"), None, vec![Effect::ClearProblem]);

    assert_eq!(fixture.host.problems().get("stamper"), None);
    assert_eq!(status_announcements(&fixture), announced + 1);
    assert!(
        !launcher_was_asked(&fixture),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn clearing_without_a_problem_announces_nothing() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    let announced = status_announcements(&fixture);

    sink.apply(&gid("stamper"), None, vec![Effect::ClearProblem]);

    assert_eq!(status_announcements(&fixture), announced);
    assert!(
        !launcher_was_asked(&fixture),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn a_report_and_a_clear_in_one_answer_apply_in_their_order() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("lost".into()), Effect::ClearProblem],
    );
    assert_eq!(fixture.host.problems().get("stamper"), None);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ClearProblem, Effect::ReportProblem("lost".into())],
    );
    assert_eq!(
        fixture.host.problems().get("stamper").map(String::as_str),
        Some("lost")
    );
}

#[test]
fn the_other_effects_of_a_background_call_still_reach_the_host_services() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("lost".into()), Effect::OpenSettings],
    );

    assert!(
        fixture
            .services
            .calls()
            .contains(&"apply_gadget_effects stamper None [\"open-settings\"]".to_string()),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn a_crash_drops_the_problem_note_of_the_gadget() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));
    fixture
        .host
        .problem_notes
        .record(&gid("crasher"), "lost".into());

    assert!(probe.crash("wasm trap: unreachable"));

    assert!(fixture.host.problems().is_empty());
}

/// A host over a gadget whose action answers `outcome`, after the
/// action ran.
fn executed_fixture(outcome: NativeOutcome) -> Fixture {
    executed_fixture_after(outcome, |_| {})
}

/// [`executed_fixture`] with `prepare` run on the host before the
/// action.
fn executed_fixture_after(outcome: NativeOutcome, prepare: impl FnOnce(&Fixture)) -> Fixture {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(
        MockGadget::new("gadget-a").with_execute_response(outcome),
    ));
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = EntryActions {
        primary: Some(Action::labeled("Do", "do-it".to_string())),
        ..EntryActions::new()
    };
    fixture
        .host
        .entry_store
        .insert(generation, &gid("gadget-a"), &[entry]);
    prepare(&fixture);
    fixture
        .host
        .execute(
            &address("gadget-a", "e1"),
            Slot::Primary,
            None,
            &*fixture.services,
        )
        .expect("executes");
    fixture
}

#[test]
fn an_action_that_reports_a_problem_leaves_a_note() {
    let fixture = executed_fixture(outcome_of(vec![Effect::ReportProblem("lost".into())]));

    assert_eq!(
        fixture.host.problems().get("gadget-a").map(String::as_str),
        Some("lost")
    );
}

#[test]
fn a_shortcut_that_reports_a_problem_leaves_a_note() {
    let (_calls, _records, fixture) =
        press_shortcut_answering_in(outcome_of(vec![Effect::ReportProblem("lost".into())]));

    assert_eq!(
        fixture.host.problems().get("things").map(String::as_str),
        Some("lost")
    );
}

#[test]
fn an_action_that_clears_its_problem_removes_the_note() {
    let fixture = executed_fixture_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
        fixture
            .host
            .problem_notes
            .record(&gid("gadget-a"), "lost".into());
    });

    assert_eq!(fixture.host.problems().get("gadget-a"), None);
}

#[test]
fn a_shortcut_that_clears_its_problem_removes_the_note() {
    let (_calls, _records, fixture) =
        press_shortcut_answering_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
            fixture
                .host
                .problem_notes
                .record(&gid("things"), "lost".into());
        });

    assert_eq!(fixture.host.problems().get("things"), None);
}

// -------------------------------------------------------
// Refreshing a gadget's search results
// -------------------------------------------------------

/// What a [`RefreshGadget`] does at its next `search`.
#[derive(Default)]
struct SearchGate {
    /// Told when the search started.
    entered: Option<std::sync::mpsc::Sender<()>>,
    /// The search waits for this before it answers.
    release: Option<std::sync::mpsc::Receiver<()>>,
}

/// A gadget that answers every search with one entry named after how
/// often it was asked, claims the prefix `r:`, and keeps the sink the
/// host gave it.
struct RefreshGadget {
    calls: std::sync::atomic::AtomicUsize,
    asked: Mutex<Vec<(String, Option<String>)>>,
    gate: Mutex<SearchGate>,
    sink: SinkSlot,
    /// How many of the next searches answer nothing, as a gadget that
    /// skipped them answers.
    silent_searches: std::sync::atomic::AtomicUsize,
}

impl RefreshGadget {
    fn new() -> (Arc<Self>, SinkSlot) {
        let sink: SinkSlot = Arc::default();
        let gadget = Arc::new(Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            asked: Mutex::default(),
            gate: Mutex::default(),
            sink: Arc::clone(&sink),
            silent_searches: std::sync::atomic::AtomicUsize::new(0),
        });
        (gadget, sink)
    }

    /// The next `count` searches answer nothing.
    fn answer_nothing_to(&self, count: usize) {
        self.silent_searches.store(count, Ordering::SeqCst);
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The next `search` announces itself and waits to be released.
    fn hold_next_search(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        *self.gate.lock().expect("not poisoned") = SearchGate {
            entered: Some(entered_tx),
            release: Some(release_rx),
        };
        (entered_rx, release_tx)
    }
}

impl ErasedSearch for RefreshGadget {
    fn search(&self, query: &str, matched_prefix: Option<&str>) -> Option<GadgetResponse> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.asked
            .lock()
            .expect("not poisoned")
            .push((query.to_owned(), matched_prefix.map(str::to_owned)));
        let gate = std::mem::take(&mut *self.gate.lock().expect("not poisoned"));
        if let Some(entered) = gate.entered {
            torchsnap_base::best_effort::discard(entered.send(()), "the test listens");
        }
        if let Some(release) = gate.release {
            release
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the search");
        }
        let silent = self
            .silent_searches
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok();
        if silent {
            return None;
        }
        Some(GadgetResponse::Results(vec![scored_entry(
            &format!("answer {call}"),
            100,
        )]))
    }

    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for RefreshGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("refresher"));
        &ID
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["r:".to_owned()])
    }

    fn set_effect_sink(
        &self,
        sink: Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    ) {
        *self.sink.lock().expect("not poisoned") = Some(sink);
    }
}

/// The messages a search sends, in order.
type Received = Arc<Mutex<Vec<SearchMessage>>>;

fn collecting_sink() -> (Arc<dyn ResultSink>, Received, std::sync::mpsc::Receiver<()>) {
    let received: Received = Arc::default();
    let kept = Arc::clone(&received);
    let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            kept.lock().expect("not poisoned").push(message);
            torchsnap_base::best_effort::discard(
                arrived_tx.send(()),
                "the test may stop listening",
            );
            Ok(())
        },
    );
    (sink, received, arrived_rx)
}

/// A [`collecting_sink`] that holds the search at its word that no inline
/// view comes, until a refresh arrived or `hold` is over. A search sends
/// that word in its last steps, so a refresh that could overtake the
/// search's `Done` does, every time.
fn sink_that_waits_at_the_inline_word(
    hold: std::time::Duration,
) -> (Arc<dyn ResultSink>, Received, std::sync::mpsc::Receiver<()>) {
    let received: Received = Arc::default();
    let kept = Arc::clone(&received);
    let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
    let (refreshed_tx, refreshed_rx) = std::sync::mpsc::channel();
    let refreshed_rx = Mutex::new(refreshed_rx);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            let refreshed = matches!(message, SearchMessage::Refreshed { .. });
            let no_inline = matches!(message, SearchMessage::Inline(None));
            kept.lock().expect("not poisoned").push(message);
            torchsnap_base::best_effort::discard(
                arrived_tx.send(()),
                "the test may stop listening",
            );
            if refreshed {
                torchsnap_base::best_effort::discard(
                    refreshed_tx.send(()),
                    "the search may have stopped waiting",
                );
            }
            if no_inline {
                // Nothing to do when the hold runs out: it means no refresh
                // came while the search was held.
                torchsnap_base::best_effort::discard(
                    refreshed_rx
                        .lock()
                        .expect("not poisoned")
                        .recv_timeout(hold),
                    "no refresh came while the search was held",
                );
            }
            Ok(())
        },
    );
    (sink, received, arrived_rx)
}

/// The messages of a search as lines, rows and inline views alike, in
/// the order they came.
fn messages_of(received: &Received) -> Vec<String> {
    received
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|message| match message {
            SearchMessage::SearchResults { entries, .. } => format!(
                "results {}",
                entries
                    .iter()
                    .map(|e| e.inner.title.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            SearchMessage::Refreshed { source, entries } => format!(
                "refreshed {source} {}",
                entries
                    .iter()
                    .map(|e| e.inner.title.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            SearchMessage::Inline(None) => "inline none".to_owned(),
            SearchMessage::Inline(Some(view)) => format!(
                "inline {}/{}{}",
                view.offer.owner,
                view.offer.key,
                if view.refreshed { " (refreshed)" } else { "" }
            ),
            SearchMessage::Note { gadget, text } => format!("note {gadget} {text}"),
            SearchMessage::Done => "done".to_owned(),
        })
        .collect()
}

/// The row batches of a search and its end: [`messages_of`] without the
/// lines about the inline view and notes.
fn titles(received: &Received) -> Vec<String> {
    messages_of(received)
        .into_iter()
        .filter(|line| !line.starts_with("inline") && !line.starts_with("note"))
        .collect()
}

/// The host of [`refreshing_host`], its gadget and the gadget's sink
/// slot, the search's sink, what the sink received, a signal per
/// message and the host services.
type RefreshRig = (
    Arc<GadgetHost>,
    Arc<RefreshGadget>,
    SinkSlot,
    Arc<dyn ResultSink>,
    Received,
    std::sync::mpsc::Receiver<()>,
    Arc<RecordingHost>,
);

/// A started host over a [`RefreshGadget`], after a search for `query`.
fn refreshing_host(query: &str) -> RefreshRig {
    refreshing_host_whose_gadget(query, |_| {})
}

/// [`refreshing_host`], with `prepare` run on the gadget before the
/// search.
fn refreshing_host_whose_gadget(query: &str, prepare: impl FnOnce(&RefreshGadget)) -> RefreshRig {
    let mut fixture = fixture();
    let (gadget, sink_slot) = RefreshGadget::new();
    prepare(&gadget);
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let services = Arc::clone(&fixture.services);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    let (sink, received, arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search(query, Arc::clone(&sink)));
    (host, gadget, sink_slot, sink, received, arrived, services)
}

#[test]
fn a_views_declared_prefix_is_known_while_its_gadget_runs() {
    let mut fixture = fixture();
    let gadget =
        Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v ")), ("plain", None)]));
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = &fixture.host;

    assert_eq!(
        host.view_prefix(&gid("notes"), "list").as_deref(),
        Some("v ")
    );
    assert_eq!(host.view_prefix(&gid("notes"), "plain"), None);
    assert_eq!(host.view_prefix(&gid("notes"), "nope"), None);
    assert_eq!(host.view_prefix(&gid("ghost"), "list"), None);
}

#[test]
fn a_view_opens_only_on_a_running_gadget_that_has_it() {
    let mut fixture = fixture();
    let gadget = Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v "))]));
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let request = |view: &str| torchsnap_gadget_services::host_api::views::OpenView {
        surface: Default::default(),
        view: view.into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    };
    let sink = || tokio::sync::mpsc::unbounded_channel().0;
    let host = &fixture.host;

    assert_eq!(
        host.open_view(&gid("notes"), request("nope"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::NoSuchView("nope".into()))
    );
    assert_eq!(
        host.open_view(&gid("notes"), request("list"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed),
        "the mock runs no sessions"
    );
    assert_eq!(
        host.open_view(&gid("ghost"), request("list"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed)
    );
    let session = torchsnap_gadget_services::host_api::views::SessionId(1);
    assert_eq!(
        host.send_view(
            &gid("notes"),
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("x".into()),
            None
        ),
        None
    );
    assert!(!host.activate_view(&gid("notes"), session, 1, "/x", Slot::Primary, stamp_now()));
    host.report_view_painted(&gid("notes"), session, 1);
    assert_eq!(
        host.open_view_link(&gid("notes"), session, 1, "/x", 0, stamp_now()),
        Err(torchsnap_gadget_services::host_api::views::LinkRefused::NotOpen)
    );
    host.want_view_excerpt(
        &gid("notes"),
        session,
        torchsnap_gadget_services::host_api::views::CollectionExcerpt {
            key_path: String::new(),
            start: 0,
            count: 50,
            selected: None,
            visible: 0..8,
        },
    );
    host.close_view(&gid("notes"), session);
}

fn stamp_now() -> UserStamp {
    UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now(),
    }
}

// -------------------------------------------------------
// The views and settings page of a native gadget, driven
// through the host
// -------------------------------------------------------

/// A native view that is one markdown link, and reports a problem as
/// it opens.
struct DocsView;

impl torchsnap_gadget_ui::View for DocsView {
    const NAME: &'static str = "docs";
    type Context = ();
    type Msg = ();

    fn open(
        _context: &(),
        _request: torchsnap_gadget_ui::OpenRequest,
    ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
        Ok((
            DocsView,
            torchsnap_gadget_ui::Cmd::report_problem("the docs are stale"),
        ))
    }

    fn update(
        &mut self,
        _context: &(),
        _event: torchsnap_gadget_ui::Event<()>,
    ) -> torchsnap_gadget_ui::Cmd<()> {
        torchsnap_gadget_ui::Cmd::none()
    }

    /// The markdown inside a div keyed `md`, since a markdown node takes
    /// no key of its own.
    fn view(&self) -> torchsnap_gadget_ui::ui::Primitive<()> {
        use torchsnap_gadget_ui::ui::{self, primitives};
        ui::Primitive::from(primitives::DivProps {
            key: Some("md".into()),
            children: vec![ui::Primitive::from(primitives::MarkdownProps {
                source: ui::Block::sanitized("[docs](https://example.com/docs)"),
            })],
            ..primitives::DivProps::default()
        })
    }
}

/// A native view of one item, whose activation the host does not
/// record as a use.
struct PlainListView;

impl torchsnap_gadget_ui::View for PlainListView {
    const NAME: &'static str = "plain";
    type Context = ();
    type Msg = ();

    fn open(
        _context: &(),
        _request: torchsnap_gadget_ui::OpenRequest,
    ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
        Ok((PlainListView, torchsnap_gadget_ui::Cmd::none()))
    }

    fn update(
        &mut self,
        _context: &(),
        _event: torchsnap_gadget_ui::Event<()>,
    ) -> torchsnap_gadget_ui::Cmd<()> {
        torchsnap_gadget_ui::Cmd::none()
    }

    fn view(&self) -> torchsnap_gadget_ui::ui::Primitive<()> {
        use torchsnap_gadget_ui::ui;
        let row = ui::list_entry(ui::ListEntry {
            actions: ui::Actions::new().primary("Run", ()),
            ..ui::ListEntry::new("one", ui::Line::sanitized("one"))
        });
        ui::list(ui::List::new(
            "items",
            ui::Line::sanitized("Items"),
            vec![row],
        ))
    }
}

/// A native gadget that runs `ui` as its views and answers one
/// statistics item (`totals`) and one action item (`clear`) of its
/// settings page. The action reports a failure.
struct NativeGadget {
    id: GadgetId,
    ui: Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>>,
}

impl ErasedSearch for NativeGadget {
    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for NativeGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn ui(&self) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>> {
        self.ui.clone()
    }

    /// `totals` is a facts tree; `button` holds an actionable, which a
    /// stats tree may not.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        let tree = match item {
            "totals" => serde_json::to_value(totals()).expect("a facts tree writes"),
            "button" => serde_json::json!({ "actionable": { "key": "go", "label": "Go",
                "actions": { "primary": { "command": "go" } },
                "child": { "text": { "text": "Go" } } } }),
            _ => anyhow::bail!("no statistics \"{item}\""),
        };
        Ok(torchsnap_gadget_ui::wire::TreeJson::from_json(
            tree.to_string(),
        ))
    }

    fn settings_action(
        &self,
        item: &str,
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        anyhow::ensure!(item == "clear", "no action \"{item}\"");
        Ok(
            torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply {
                message: Some("the cache is locked".into()),
                notice: None,
            },
        )
    }
}

/// A host over native gadgets, each started, as `(id, views)`.
fn native_fixture(
    gadgets: Vec<(
        &'static str,
        Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>>,
    )>,
) -> Fixture {
    let mut fixture = fixture();
    for (id, ui) in gadgets {
        fixture.add_gadget(Arc::new(NativeGadget { id: gid(id), ui }));
    }
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    for slot in &fixture.host.slots {
        slot.start();
    }
    fixture
}

fn notes_fixture(
    notes: &Arc<torchsnap_gadget_services::host_api::views::native::testing::Notes>,
) -> Fixture {
    let views = torchsnap_gadget_services::host_api::views::ViewHost::<
        torchsnap_gadget_services::host_api::views::native::testing::NotesView,
    >::new(Arc::clone(notes));
    native_fixture(vec![("notes", Some(Arc::new(views)))])
}

type ViewMessages =
    tokio::sync::mpsc::UnboundedReceiver<torchsnap_gadget_services::host_api::views::ViewMessage>;

/// The next message of a session, waited for at most ten seconds.
fn next_view_message(
    messages: &mut ViewMessages,
) -> torchsnap_gadget_services::host_api::views::ViewMessage {
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), messages.recv())
            .await
            .expect("a message comes")
            .expect("the lane keeps the channel open")
    })
}

/// The facts the native fixture answers for its `totals` item.
fn totals() -> torchsnap_ui_kit::Primitive<String> {
    use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
    use torchsnap_ui_kit::text::Line;
    facts(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(vec![Fact {
            label: Line::sanitized("Entries"),
            value: FactValue::Text(Line::sanitized("3")),
        }])
    })
}

/// The next message, which must be an update: its tree version and the
/// tree when it changed.
fn next_update(
    messages: &mut ViewMessages,
) -> (
    u64,
    Option<Arc<torchsnap_gadget_services::host_api::views::ViewTree>>,
) {
    match next_view_message(messages) {
        torchsnap_gadget_services::host_api::views::ViewMessage::Update {
            version, tree, ..
        } => (version, tree),
        other => panic!("an update, got {other:?}"),
    }
}

/// Where the item `key` of a tree stands.
fn item_path(tree: &torchsnap_gadget_services::host_api::views::ViewTree, key: &str) -> String {
    torchsnap_gadget_ui_host::index::index(&tree.tree)
        .actionables
        .iter()
        .find(|actionable| actionable.item && actionable.key == key)
        .unwrap_or_else(|| panic!("the tree holds the item {key}"))
        .path
        .clone()
}

fn open_notes(
    host: &GadgetHost,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    ViewMessages,
    u64,
    Arc<torchsnap_gadget_services::host_api::views::ViewTree>,
) {
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let session = host
        .open_view(
            &gid("notes"),
            torchsnap_gadget_services::host_api::views::native::testing::request("notes", ""),
            sink,
        )
        .expect("the running gadget opens its view");
    let (version, tree) = next_update(&mut messages);
    (session, messages, version, tree.expect("the first tree"))
}

#[test]
fn a_native_view_opens_through_the_host_and_shows_its_first_tree() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&[
        "milk", "bread",
    ]);
    let fixture = notes_fixture(&notes);

    let (_session, _messages, version, tree) = open_notes(&fixture.host);

    assert_eq!(version, 1);
    let keys: Vec<&str> = torchsnap_gadget_ui_host::index::index(&tree.tree)
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .map(|actionable| actionable.key)
        .collect();
    assert_eq!(keys, ["milk", "bread"]);
    assert!(notes.take_log().iter().any(|line| line == "open:"));
}

#[test]
fn activating_a_view_item_runs_its_action_and_records_its_use() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, mut messages, version, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");

    assert!(host.activate_view(
        &gid("notes"),
        session,
        version,
        &milk,
        Slot::Primary,
        stamp_now()
    ));

    next_update(&mut messages);
    assert!(
        notes
            .take_log()
            .iter()
            .any(|line| line.contains("Add(\"milk\")")),
        "the view heard its action"
    );
    // The write goes to the blocking pool, so it lands after the call.
    super::tests::setting_dispatch::wait_until("the frecency write of the item", || {
        host.frecency.score(&address("notes", "view:notes:milk")) > 0
    });
}

#[test]
fn activating_an_item_of_a_view_that_does_not_ask_for_it_records_no_use() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let views = torchsnap_gadget_services::host_api::views::ViewHost::<
        torchsnap_gadget_services::host_api::views::native::testing::NotesView,
    >::new(Arc::clone(&notes));
    let plain =
        torchsnap_gadget_services::host_api::views::ViewHost::<PlainListView>::new(Arc::new(()));
    let fixture = native_fixture(vec![
        ("lists", Some(Arc::new(plain))),
        ("notes", Some(Arc::new(views))),
    ]);
    let host = &fixture.host;
    let open = |gadget: &str, view: &str| {
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        let session = host
            .open_view(
                &gid(gadget),
                torchsnap_gadget_services::host_api::views::native::testing::request(view, ""),
                sink,
            )
            .expect("opens");
        let (version, tree) = next_update(&mut messages);
        (session, version, tree.expect("a tree"), messages)
    };
    let (plain_session, plain_version, plain_tree, _plain_messages) = open("lists", "plain");
    let (notes_session, notes_version, notes_tree, _notes_messages) = open("notes", "notes");

    assert!(host.activate_view(
        &gid("lists"),
        plain_session,
        plain_version,
        &item_path(&plain_tree, "one"),
        Slot::Primary,
        stamp_now()
    ));
    assert!(host.activate_view(
        &gid("notes"),
        notes_session,
        notes_version,
        &item_path(&notes_tree, "milk"),
        Slot::Primary,
        stamp_now()
    ));

    // Both writes go to the blocking pool; once the one that is due has
    // landed, the one that is not due had its chance to as well.
    super::tests::setting_dispatch::wait_until("the frecency write of the item", || {
        host.frecency.score(&address("notes", "view:notes:milk")) > 0
    });
    assert_eq!(host.frecency.score(&address("lists", "view:plain:one")), 0);
}

#[test]
fn an_activation_the_session_cannot_take_is_dropped() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, _messages, version, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");

    for (version, path, slot) in [
        (version + 1, milk.as_str(), Slot::Primary),
        (version, "/nowhere", Slot::Primary),
        (version, milk.as_str(), Slot::Delete),
    ] {
        assert!(
            !host.activate_view(&gid("notes"), session, version, path, slot, stamp_now()),
            "{version} {path} {slot:?}"
        );
    }
}

#[test]
fn a_tree_the_launcher_painted_drops_the_actions_of_the_older_ones() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, mut messages, first, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");
    assert!(
        host.send_view(
            &gid("notes"),
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("zz".into()),
            None
        )
        .is_some()
    );
    let (second, _) = next_update(&mut messages);
    assert!(second > first);
    assert!(
        host.activate_view(
            &gid("notes"),
            session,
            first,
            &milk,
            Slot::Primary,
            stamp_now()
        ),
        "the first tree is held until a later one is painted"
    );

    host.report_view_painted(&gid("notes"), session, second);

    assert!(!host.activate_view(
        &gid("notes"),
        session,
        first,
        &milk,
        Slot::Primary,
        stamp_now()
    ));
}

#[test]
fn the_excerpt_the_launcher_shows_makes_the_view_call_again() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, mut messages, _version, _tree) = open_notes(host);

    host.want_view_excerpt(
        &gid("notes"),
        session,
        torchsnap_gadget_services::host_api::views::CollectionExcerpt {
            key_path: String::new(),
            start: 0,
            count: 50,
            selected: None,
            visible: 0..8,
        },
    );

    next_update(&mut messages);
}

#[test]
fn closing_a_view_ends_its_session() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, _messages, _version, _tree) = open_notes(host);
    let query = || torchsnap_gadget_services::host_api::views::UiEvent::Query("m".into());
    assert!(
        host.send_view(&gid("notes"), session, query(), None)
            .is_some()
    );

    host.close_view(&gid("notes"), session);

    assert_eq!(host.send_view(&gid("notes"), session, query(), None), None);
}

#[test]
fn a_native_view_reports_through_the_sink_and_opens_its_links_through_the_services() {
    let docs = Arc::new(torchsnap_gadget_services::host_api::views::ViewHost::<
        DocsView,
    >::new(Arc::new(())));
    let fixture = native_fixture(vec![("docs", Some(docs))]);
    let host = &fixture.host;
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let session = host
        .open_view(
            &gid("docs"),
            torchsnap_gadget_services::host_api::views::native::testing::request("docs", ""),
            sink,
        )
        .expect("opens");
    let (version, _) = next_update(&mut messages);
    // The lane honours the effects of a call before it takes the next
    // one, so the answer to a second call says the first is done.
    assert!(
        host.send_view(
            &gid("docs"),
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("q".into()),
            None
        )
        .is_some()
    );
    next_update(&mut messages);

    assert_eq!(
        host.problems().get("docs").map(String::as_str),
        Some("the docs are stale"),
        "the effects of the view reach the host's sink"
    );
    let opened = host
        .open_view_link(&gid("docs"), session, version, "/md/#0", 0, stamp_now())
        .expect("the https link opens");
    assert_eq!(opened.host(), "example.com");
    assert!(
        fixture.services.wait_for_call(
            "open_url https://example.com/docs",
            std::time::Duration::from_secs(10)
        ),
        "{:?}",
        fixture.services.calls()
    );
    assert_eq!(
        host.open_view_link(&gid("docs"), session, version, "/md", 1, stamp_now()),
        Err(torchsnap_gadget_services::host_api::views::LinkRefused::NoSuchLink)
    );
}

#[test]
fn the_stats_and_actions_of_a_settings_page_go_to_the_gadget_that_owns_them() {
    let fixture = native_fixture(vec![("pager", None)]);
    let host = &fixture.host;

    let tree = host
        .stats(&gid("pager"), "totals")
        .expect("the gadget answers");
    assert_eq!(tree, totals());
    let error = host
        .stats(&gid("pager"), "other")
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no statistics \"other\"");
    let refused = host
        .stats(&gid("pager"), "button")
        .expect_err("a stats tree may hold nothing to run");
    assert!(
        format!("{refused:#}").contains("a tree the host refused"),
        "{refused:#}"
    );

    let reply = host
        .settings_action(&gid("pager"), "clear", None)
        .expect("answers");
    assert_eq!(reply.message.as_deref(), Some("the cache is locked"));
    let error = host
        .settings_action(&gid("pager"), "other", None)
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no action \"other\"");
}

#[test]
fn the_stats_and_actions_of_a_gadget_that_is_unknown_or_off_are_refused() {
    let fixture = native_fixture(vec![("pager", None)]);
    let host = &fixture.host;

    let unknown = host.stats(&gid("ghost"), "totals").expect_err("unknown");
    assert_eq!(unknown.to_string(), "unknown gadget source: ghost");
    let unknown = host
        .settings_action(&gid("ghost"), "clear", None)
        .expect_err("unknown");
    assert_eq!(unknown.to_string(), "unknown gadget source: ghost");

    host.slots[0].enabled.store(false, Ordering::SeqCst);
    let off = host.stats(&gid("pager"), "totals").expect_err("off");
    assert_eq!(off.to_string(), "gadget `pager` is disabled");
    let off = host
        .settings_action(&gid("pager"), "clear", None)
        .expect_err("off");
    assert_eq!(off.to_string(), "gadget `pager` is disabled");
}

#[test]
fn an_effect_dropped_for_want_of_a_stamp_is_named_in_the_console() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::Dismiss, Effect::ShowMessage("lone".into())],
    );

    let dropped: Vec<String> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.effect")
        .map(|record| record.message.clone())
        .collect();
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert!(dropped[0].contains("the dismiss effect"), "{dropped:?}");
    assert!(
        dropped[1].contains("the show-message effect"),
        "{dropped:?}"
    );
}

#[test]
fn an_inline_answer_for_a_search_that_is_over_still_reports_a_closed_sink() {
    let fixture = fixture();
    let generation = fixture.host.entry_store.begin_search();
    let closed: Arc<dyn ResultSink> = Arc::new(
        |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            Err(torchsnap_gadget_services::host_api::sinks::SinkClosed)
        },
    );
    let open: Arc<dyn ResultSink> = Arc::new(
        |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> { Ok(()) },
    );
    let refused = |reason: &str| InlineAnswer::Refused(reason.into());

    assert!(
        fixture
            .host
            .update_inline(generation, &gid("a"), refused("too wide"), false, &*closed),
        "the note for the refusal met the closed sink"
    );
    assert!(
        !fixture
            .host
            .update_inline(generation, &gid("b"), refused("too wide"), false, &*open),
        "an open sink stays open"
    );
}

#[test]
fn an_action_in_an_empty_slot_writes_one_error_naming_the_slot() {
    let records = records_of_executing("e1", Slot::Secondary);

    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.execute");
    assert!(
        records[0].message.contains("no action in slot Secondary"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_view_item_records_frecency_under_its_view_only_when_the_view_asks() {
    let activated =
        |item_key: Option<&str>| torchsnap_gadget_services::host_api::views::Activated {
            view: "calc".into(),
            item_key: item_key.map(str::to_owned),
            seq: 1,
        };
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::Primary, true),
        Some(ItemId::new("view:calc:h1"))
    );
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::Copy, true),
        Some(ItemId::new("view:calc:h1"))
    );
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::Primary, false),
        None
    );
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::OpenSettings, true),
        None
    );
    assert_eq!(
        view_frecency_key(&activated(None), Slot::Primary, true),
        None,
        "an inline"
    );
}

#[test]
fn a_query_routed_to_a_view_calls_no_search() {
    let mut fixture = fixture();
    let gadget = Arc::new(
        MockGadget::new("notes")
            .with_prefixes(&["vs "])
            .with_views(&[("list", Some("v "))])
            .with_search_response(GadgetResponse::Results(vec![scored_entry("row", 100)])),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    fixture.host.slots[0].running.store(true, Ordering::SeqCst);

    assert_eq!(
        fixture.host.route("v milk"),
        Route::View {
            gadget: gid("notes"),
            view: "list".into(),
            prefix: "v ".into(),
        }
    );
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("v milk", Arc::clone(&sink)));
    assert_eq!(gadget.searches(), 0);
    assert_eq!(titles(&received), ["done"]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("vs milk", sink));
    assert_eq!(gadget.searches(), 1);
    assert_eq!(titles(&received), ["results row", "done"]);
}

/// A host with one running gadget `notes` that answers every search with
/// a row, and the gadget.
fn host_with_a_notes_gadget(gadget: MockGadget) -> (Fixture, Arc<MockGadget>) {
    let mut fixture = fixture();
    let gadget = Arc::new(
        gadget.with_search_response(GadgetResponse::Results(vec![scored_entry("row", 100)])),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    fixture.host.slots[0].running.store(true, Ordering::SeqCst);
    (fixture, gadget)
}

#[test]
fn the_root_search_asks_a_gadget_that_says_nothing_about_it() {
    let (fixture, gadget) =
        host_with_a_notes_gadget(MockGadget::new("notes").with_prefixes(&["n "]));

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(gadget.searches(), 1);
    assert_eq!(titles(&received), ["results ", "results row", "done"]);
}

#[test]
fn the_root_search_leaves_a_gadget_whose_manifest_says_root_false() {
    let (fixture, gadget) = host_with_a_notes_gadget(
        MockGadget::new("notes")
            .with_prefixes(&["n "])
            .leaving_the_root_search(),
    );

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(
        gadget.searches(),
        0,
        "no call for a keystroke without a prefix"
    );
    assert_eq!(titles(&received), ["results ", "done"]);
}

#[test]
fn a_prefix_still_reaches_a_gadget_that_left_the_root_search() {
    let (fixture, gadget) = host_with_a_notes_gadget(
        MockGadget::new("notes")
            .with_prefixes(&["n "])
            .leaving_the_root_search(),
    );

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("n milk", sink));

    assert_eq!(gadget.searches(), 1);
    assert_eq!(titles(&received), ["results row", "done"]);
}

#[test]
fn behind_a_prefix_rows_of_equal_score_keep_the_gadgets_order_with_their_frecency_bonus() {
    let mut fixture = fixture();
    let gadget = Arc::new(
        MockGadget::new("notes")
            .with_prefixes(&["n "])
            .with_search_response(GadgetResponse::Results(vec![
                scored_entry("zeta", 0),
                scored_entry("alpha", 0),
                scored_entry("yak", 0),
                scored_entry("beta", 0),
            ])),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    fixture.host.slots[0].running.store(true, Ordering::SeqCst);
    // One use each, moments ago, gives both the same bonus.
    fixture.host.frecency.record(&address("notes", "yak"));
    fixture.host.frecency.record(&address("notes", "beta"));

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("n milk", sink));

    assert_eq!(titles(&received), ["results yak,beta,zeta,alpha", "done"]);
}

#[test]
fn a_gadget_that_left_the_root_search_does_not_hold_back_the_others() {
    let mut fixture = fixture();
    let quiet = Arc::new(
        MockGadget::new("quiet")
            .with_inline_permission()
            .leaving_the_root_search()
            .with_search_response(GadgetResponse::Results(vec![scored_entry("quiet", 100)])),
    );
    let loud = Arc::new(
        MockGadget::new("loud")
            .with_search_response(GadgetResponse::Results(vec![scored_entry("loud", 100)])),
    );
    fixture.add_gadget(Arc::clone(&quiet) as Arc<dyn Gadget>);
    fixture.add_gadget(Arc::clone(&loud) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    for slot in &fixture.host.slots {
        slot.running.store(true, Ordering::SeqCst);
    }

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(quiet.searches(), 0);
    assert_eq!(loud.searches(), 1);
    assert!(titles(&received).contains(&"results loud".to_owned()));
    assert!(
        titles(&received).contains(&"done".to_owned()),
        "the search ends although the left-out gadget may offer an inline view"
    );
}

#[test]
fn a_refresh_answers_the_prefix_search_again_and_sends_the_new_entries() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    assert_eq!(titles(&received), ["results answer 1", "done"]);

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
    assert_eq!(
        gadget.asked.lock().expect("not poisoned").last(),
        Some(&("weather".to_owned(), Some("r:".to_owned()))),
        "it asks what the keystroke asked"
    );
}

#[test]
fn a_refresh_after_a_fan_out_search_asks_the_whole_query_without_a_prefix() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("weather");

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert!(
        titles(&received)
            .iter()
            .any(|line| line == "refreshed refresher answer 2"),
        "{:?}",
        titles(&received)
    );
    assert_eq!(
        gadget.asked.lock().expect("not poisoned").last(),
        Some(&("weather".to_owned(), None))
    );
}

/// A gadget that skipped the keystroke's search (it was busy) answers
/// nothing; the refresh it asks for once its call ended still runs.
#[test]
fn a_gadget_that_answered_nothing_is_searched_again_on_its_refresh() {
    let (host, _gadget, _, _sink, received, _arrived, _services) =
        refreshing_host_whose_gadget("weather", |gadget| gadget.answer_nothing_to(1));
    let before = titles(&received);
    assert!(
        !before.iter().any(|line| line.contains("answer")),
        "{before:?}"
    );

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
}

#[test]
fn a_refresh_that_answers_nothing_again_sends_nothing() {
    let (host, _gadget, _, _sink, received, _arrived, _services) =
        refreshing_host_whose_gadget("weather", |gadget| gadget.answer_nothing_to(2));
    let before = titles(&received);

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(titles(&received), before, "no batch, so nothing is evicted");
}

#[test]
fn a_refresh_of_a_gadget_the_search_did_not_ask_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("somebody-else")));

    assert_eq!(gadget.calls(), 1);
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_after_a_newer_search_began_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    host.entry_store.begin_search();

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(gadget.calls(), 1, "the gadget is not even asked");
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_whose_search_moved_on_while_the_gadget_answered_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    let (entered, release) = gadget.hold_next_search();
    let refreshing = {
        let host = Arc::clone(&host);
        std::thread::spawn(move || {
            torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")))
        })
    };
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh asks the gadget");

    host.entry_store.begin_search();
    release.send(()).expect("the search waits");
    refreshing.join().expect("the refresh ends");

    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_for_a_gadget_that_is_off_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    host.slots[0].enabled.store(false, Ordering::SeqCst);

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(gadget.calls(), 1);
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_after_the_search_ended_is_dropped() {
    let (host, gadget, _, sink, received, _arrived, _services) = refreshing_host("r:weather");

    host.end_search(&sink);
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(gadget.calls(), 1);
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

// ---- a gadget that panics while it is searched --------

/// A started host over `gadgets`, all running, with the collector its
/// console writes to.
fn running_host(gadgets: Vec<MockGadget>) -> (Fixture, Collector) {
    let mut fixture = fixture();
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    for gadget in gadgets {
        fixture.add_gadget(Arc::new(gadget));
    }
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    for slot in &fixture.host.slots {
        slot.running.store(true, Ordering::SeqCst);
    }
    (fixture, collector)
}

/// The gadget and message of every error record about a search.
fn search_errors(collector: &Collector) -> Vec<(Option<String>, String)> {
    collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.search"
                && record.level == torchsnap_base::console::Level::Error
        })
        .map(|record| {
            (
                record.gadget.as_deref().map(str::to_owned),
                record.message.to_string(),
            )
        })
        .collect()
}

fn panic_record(gadget: &str, call: &str) -> (Option<String>, String) {
    (
        Some(gadget.to_owned()),
        format!("The gadget panicked in {call}(): gadget bug in {call}"),
    )
}

fn answering(id: &str) -> MockGadget {
    MockGadget::new(id).with_search_response(GadgetResponse::Results(vec![scored_entry(id, 100)]))
}

#[test]
fn a_panic_behind_a_prefix_ends_the_search_without_rows() {
    let (fixture, collector) = running_host(vec![
        answering("broken")
            .with_prefixes(&["b "])
            .panicking_from_search(1),
    ]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("b milk", sink));

    assert_eq!(titles(&received), ["results ", "done"]);
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "search")]
    );
}

#[test]
fn a_panic_of_one_gadget_keeps_the_rows_of_the_others() {
    let (fixture, collector) = running_host(vec![
        answering("broken")
            .with_inline_permission()
            .panicking_from_search(1),
        answering("sound"),
    ]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(titles(&received), ["results ", "results sound", "done"]);
    assert!(messages_of(&received).contains(&"inline none".to_owned()));
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "search")]
    );
}

#[test]
fn a_panic_in_entries_keeps_the_catalog_of_the_others() {
    let catalog_entry = |title: &str| CatalogEntry {
        id: ItemId::new(title),
        title: title.to_owned(),
        subtitle: None,
        icon: None,
        keywords: vec![],
        actions: EntryActions::new(),
    };
    let (fixture, collector) = running_host(vec![
        MockGadget::new("broken").panicking_in_entries(),
        MockGadget::new("sound").with_catalog_entries(vec![catalog_entry("milk")]),
    ]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(titles(&received), ["results milk", "done"]);
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "entries")]
    );
}

#[test]
fn a_panic_in_a_refresh_leaves_the_shown_rows() {
    let (fixture, collector) = running_host(vec![answering("broken").panicking_from_search(2)]);
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    torchsnap_base::runtime::block_on(fixture.host.refresh_run(&gid("broken")));

    assert_eq!(titles(&received), ["results ", "results broken", "done"]);
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "search")]
    );
}

// ---- what a search answer without rows means ----------

fn entry_of(id: &str) -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_owned(),
        subtitle: None,
        icon: None,
        score: 1,
        title_positions: torchsnap_base::unicode::Utf16Positions::empty(),
        subtitle_positions: torchsnap_base::unicode::Utf16Positions::empty(),
        actions: EntryActions::new().primary("Open", id.to_owned()),
    }
}

/// The messages a search sends to the launcher when the one gadget
/// answers `response`.
fn messages_for_answer(response: GadgetResponse) -> Vec<String> {
    let mut fixture = fixture();
    fixture.add_gadget(
        Arc::new(MockGadget::new("answerer").with_search_response(response)) as Arc<dyn Gadget>,
    );
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search("anything", sink));
    titles(&received)
}

#[test]
fn a_gadget_with_no_rows_tree_sends_no_batch() {
    let messages = messages_for_answer(GadgetResponse::WithInline {
        inline: InlineAnswer::None,
        results: None,
    });
    assert_eq!(messages, ["results ", "done"], "the catalog batch and done");
}

#[test]
fn a_gadget_with_an_empty_rows_tree_sends_the_batch_that_evicts() {
    let messages = messages_for_answer(GadgetResponse::Results(vec![]));
    assert_eq!(messages, ["results ", "results ", "done"]);
}

#[test]
fn a_gadget_with_rows_next_to_an_inline_answer_sends_its_rows() {
    let messages = messages_for_answer(GadgetResponse::WithInline {
        inline: InlineAnswer::None,
        results: Some(vec![entry_of("a")]),
    });
    assert_eq!(messages, ["results ", "results a", "done"]);
}

// ---- inline views ---------------------------------------

fn inline_offer(owner: &str, key: &str, score: u32) -> InlineOffer {
    InlineOffer {
        owner: gid(owner),
        key: key.to_owned(),
        title: format!("{owner} says"),
        score,
        actions: EntryActions::new().primary("Run", format!("{owner}-run")),
        content: torchsnap_ui_kit::components::horizontal_divider(),
        icons: Default::default(),
        markdown: Default::default(),
        images: Default::default(),
    }
}

fn offering(owner: &str, key: &str, score: u32) -> GadgetResponse {
    GadgetResponse::WithInline {
        inline: InlineAnswer::Offer(Box::new(inline_offer(owner, key, score))),
        results: None,
    }
}

fn taking_back() -> GadgetResponse {
    GadgetResponse::WithInline {
        inline: InlineAnswer::None,
        results: None,
    }
}

/// A gadget that answers with the next of its scripted answers and
/// repeats the last one, and writes down every command it runs. It
/// keeps the crash hook the host gives it, and its next search can be
/// held.
struct ScriptedGadget {
    id: GadgetId,
    prefixes: Vec<String>,
    answers: Mutex<Vec<GadgetResponse>>,
    ran: Arc<Mutex<Vec<String>>>,
    hook: Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    gate: Mutex<SearchGate>,
}

impl ScriptedGadget {
    fn new(id: &str, answers: Vec<GadgetResponse>) -> Arc<Self> {
        Arc::new(Self {
            id: gid(id),
            prefixes: Vec::new(),
            answers: Mutex::new(answers),
            ran: Arc::default(),
            hook: Mutex::default(),
            gate: Mutex::default(),
        })
    }

    fn with_prefix(id: &str, prefix: &str, answers: Vec<GadgetResponse>) -> Arc<Self> {
        Arc::new(Self {
            id: gid(id),
            prefixes: vec![prefix.to_owned()],
            answers: Mutex::new(answers),
            ran: Arc::default(),
            hook: Mutex::default(),
            gate: Mutex::default(),
        })
    }

    fn ran(&self) -> Vec<String> {
        self.ran.lock().expect("not poisoned").clone()
    }

    /// Call the hook the host installed, as a crashed gadget does.
    fn crash(&self) -> bool {
        let hook = self
            .hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook("wasm trap: unreachable".to_owned(), None)
    }

    /// The next `search` announces itself and waits to be released.
    fn hold_next_search(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        *self.gate.lock().expect("not poisoned") = SearchGate {
            entered: Some(entered_tx),
            release: Some(release_rx),
        };
        (entered_rx, release_tx)
    }
}

impl Gadget for ScriptedGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(self.prefixes.as_slice())
    }

    fn set_crash_hook(
        &self,
        hook: torchsnap_gadget_services::host_api::gadget_contract::CrashHook,
    ) {
        *self.hook.lock().expect("not poisoned") = Some(hook);
    }

    fn may_offer_inline(&self) -> bool {
        true
    }
}

impl ErasedSearch for ScriptedGadget {
    fn search(&self, _query: &str, _prefix: Option<&str>) -> Option<GadgetResponse> {
        let gate = std::mem::take(&mut *self.gate.lock().expect("not poisoned"));
        if let Some(entered) = gate.entered {
            torchsnap_base::best_effort::discard(entered.send(()), "the test listens");
        }
        if let Some(release) = gate.release {
            release
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the search");
        }
        let mut answers = self.answers.lock().expect("not poisoned");
        if answers.len() > 1 {
            Some(answers.remove(0))
        } else {
            answers.first().cloned()
        }
    }

    fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
        self.execute_stamped(command, None)
    }

    fn execute_stamped(
        &self,
        command: &str,
        _stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        self.ran
            .lock()
            .expect("not poisoned")
            .push(command.to_owned());
        Ok(NativeOutcome::none())
    }
}

/// A started host over `gadgets` (each with the kind it was loaded
/// from), and the notes clock a test moves.
fn inline_host(
    gadgets: Vec<(Arc<ScriptedGadget>, GadgetSourceKind)>,
) -> (
    Arc<GadgetHost>,
    Arc<torchsnap_gadget_runtime::runtime::clock::FakeClock>,
    Arc<RecordingHost>,
) {
    let mut fixture = fixture();
    for (gadget, kind) in gadgets {
        fixture.add_gadget_of_kind(gadget, kind);
    }
    let services = Arc::clone(&fixture.services);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let clock = torchsnap_gadget_runtime::runtime::clock::FakeClock::new();
    fixture.host.set_notes_clock(
        Arc::clone(&clock) as Arc<dyn torchsnap_gadget_runtime::runtime::clock::Clock>
    );
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    for slot in &host.slots {
        slot.running.store(true, Ordering::SeqCst);
    }
    (host, clock, services)
}

fn search_messages(host: &Arc<GadgetHost>, query: &str) -> (Received, Vec<String>) {
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search(query, sink));
    let lines = messages_of(&received);
    (received, lines)
}

fn only(lines: &[String], start: &str) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.starts_with(start))
        .cloned()
        .collect()
}

#[test]
fn the_best_inline_of_all_gadgets_is_the_last_one_sent() {
    let (host, _, _) = inline_host(vec![
        (
            ScriptedGadget::new("a", vec![offering("a", "k", 400)]),
            GadgetSourceKind::User,
        ),
        (
            ScriptedGadget::new("b", vec![offering("b", "k", 900)]),
            GadgetSourceKind::User,
        ),
    ]);
    let (_, lines) = search_messages(&host, "anything");
    let inlines = only(&lines, "inline");
    assert_eq!(
        inlines.last().map(String::as_str),
        Some("inline b/k"),
        "{lines:?}"
    );
    assert!(!inlines.contains(&"inline none".to_owned()), "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("done"));
}

// ---- the order of a gadget's search calls ---------------

/// A gadget that claims `o:` and writes down the order of every search
/// call it gets.
struct OrderRecorder {
    orders: Mutex<Vec<torchsnap_gadget_services::host_api::entry_store::SearchOrder>>,
}

impl ErasedSearch for OrderRecorder {
    fn search_ordered(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        order: torchsnap_gadget_services::host_api::entry_store::SearchOrder,
    ) -> Option<GadgetResponse> {
        self.orders.lock().expect("not poisoned").push(order);
        Some(GadgetResponse::Results(Vec::new()))
    }

    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for OrderRecorder {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("recorder"));
        &ID
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["o:".to_owned()])
    }
}

/// A gadget that skips a call a newer one overtook needs the order of
/// every call. A plain `search` call carries none and would never be
/// skipped, nor skip the stale call it overtakes.
#[test]
fn the_host_calls_a_gadgets_search_only_with_an_order() {
    let source = include_str!("lib.rs");
    let host_code = source
        .split("\n#[cfg(test)]\npub(super) mod tests {")
        .next()
        .expect("split yields a first part");
    assert!(
        !host_code.contains(".search("),
        "the host calls `search` without an order; call `search_ordered`"
    );
}

#[test]
fn every_search_call_of_the_host_comes_later_in_its_order_than_the_one_before() {
    use torchsnap_gadget_services::host_api::entry_store::SearchOrder;
    let recorder = Arc::new(OrderRecorder {
        orders: Mutex::default(),
    });
    let mut fixture = fixture();
    fixture.add_gadget(Arc::clone(&recorder) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);

    let _ = search_messages(&host, "plain");
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("recorder")));
    let _ = search_messages(&host, "o:prefixed");
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("recorder")));

    let keys: Vec<_> = recorder
        .orders
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|order| match order {
            SearchOrder::Host {
                generation,
                sequence,
            } => (*generation, *sequence),
            SearchOrder::Latest => panic!("the host gave a call no order"),
        })
        .collect();
    assert_eq!(keys.len(), 4, "{keys:?}");
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
    assert_eq!(keys[0].0, keys[1].0, "a refresh belongs to its search");
    assert_eq!(keys[2].0, keys[3].0, "a refresh belongs to its search");
}

// ---- when the definitive "no inline" goes out ------------

/// The lines of a fan-out search over `quick` and a [`RefreshGadget`]
/// that holds its answer, read once `inline none` arrived (or the
/// wait for it ran out) and before the held gadget answers.
fn lines_while_a_slow_gadget_answers(quick: MockGadget) -> Vec<String> {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(quick));
    let (slow, _sink_slot) = RefreshGadget::new();
    fixture.add_gadget(Arc::clone(&slow) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    for slot in &host.slots {
        slot.running.store(true, Ordering::SeqCst);
    }
    let (entered, release) = slow.hold_next_search();
    let (sink, received, arrived) = collecting_sink();
    let searching = Arc::clone(&host);
    let search = std::thread::spawn(move || {
        torchsnap_base::runtime::block_on(searching.search("q", sink));
    });
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the search reaches the slow gadget");

    // Well inside the 10 s the held gadget waits for its release, so
    // a search that sends nothing yet fails on the lines, not on the
    // gadget giving up.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !messages_of(&received).contains(&"inline none".to_owned()) {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if arrived.recv_timeout(left).is_err() {
            break;
        }
    }
    let lines = messages_of(&received);
    release.send(()).expect("the slow gadget waits");
    search.join().expect("the search does not panic");
    lines
}

#[test]
fn an_inline_gadget_answering_nothing_sends_the_none_before_a_slow_gadget_answers() {
    let lines = lines_while_a_slow_gadget_answers(MockGadget::new("calc").with_inline_permission());
    assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
}

#[test]
fn an_inline_gadget_answering_without_a_view_sends_the_none_before_a_slow_gadget_answers() {
    let lines = lines_while_a_slow_gadget_answers(
        MockGadget::new("calc")
            .with_inline_permission()
            .with_search_response(taking_back()),
    );
    assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
}

#[test]
fn without_an_inline_gadget_the_none_follows_the_catalog_batch() {
    let lines = lines_while_a_slow_gadget_answers(MockGadget::new("plain"));
    assert_eq!(lines, ["results ", "inline none"]);
}

#[test]
fn a_search_without_an_inline_sends_one_definitive_none_before_done() {
    let (host, _, _) = inline_host(vec![(
        ScriptedGadget::new("a", vec![GadgetResponse::Results(vec![])]),
        GadgetSourceKind::User,
    )]);
    let (_, lines) = search_messages(&host, "anything");
    assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
    let n = lines.len();
    assert_eq!(&lines[n - 2..], ["inline none", "done"]);
}

#[test]
fn an_empty_query_sends_no_inline_message() {
    let (host, _, _) = inline_host(vec![]);
    let (_, lines) = search_messages(&host, "");
    assert_eq!(lines, ["done"]);
}

#[test]
fn a_tie_goes_to_a_bundled_gadget_even_when_its_id_sorts_later() {
    let tied = || {
        vec![
            (
                ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new(
                    "app-torchsnap-calculator",
                    vec![offering("app-torchsnap-calculator", "k", 1_000)],
                ),
                GadgetSourceKind::System,
            ),
        ]
    };
    let (host, _, _) = inline_host(tied());
    let (_, lines) = search_messages(&host, "x");
    assert_eq!(
        only(&lines, "inline").last().map(String::as_str),
        Some("inline app-torchsnap-calculator/k")
    );
}

#[test]
fn a_user_gadget_with_the_id_of_a_bundled_one_is_not_bundled() {
    // A release-shaped host has no development ids: a user gadget
    // called `app-torchsnap-calculator` is somebody else's.
    let (host, _, _) = inline_host(vec![
        (
            ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
            GadgetSourceKind::User,
        ),
        (
            ScriptedGadget::new(
                "app-torchsnap-calculator",
                vec![offering("app-torchsnap-calculator", "k", 1_000)],
            ),
            GadgetSourceKind::User,
        ),
    ]);
    let (_, lines) = search_messages(&host, "x");
    assert_eq!(
        only(&lines, "inline").last().map(String::as_str),
        Some("inline aaa/k")
    );
}

#[test]
fn a_development_gadget_is_bundled_only_when_bundled_toml_lists_it() {
    let build = |listed: &[&str]| {
        let (host, _, _) = inline_host(vec![
            (
                ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new(
                    "app-torchsnap-calculator",
                    vec![offering("app-torchsnap-calculator", "k", 1_000)],
                ),
                GadgetSourceKind::Dev,
            ),
        ]);
        host.set_bundled_dev_ids(listed.iter().map(|id| gid(id)).collect());
        let (_, lines) = search_messages(&host, "x");
        only(&lines, "inline").last().cloned()
    };
    assert_eq!(
        build(&["app-torchsnap-calculator"]).as_deref(),
        Some("inline app-torchsnap-calculator/k")
    );
    assert_eq!(build(&[]).as_deref(), Some("inline aaa/k"));
}

#[test]
fn the_prefix_path_offers_the_inline_of_its_one_gadget() {
    let (host, _, _) = inline_host(vec![(
        ScriptedGadget::with_prefix("calc", "=", vec![offering("calc", "k", 10)]),
        GadgetSourceKind::User,
    )]);
    let (_, lines) = search_messages(&host, "=1+1");
    assert_eq!(only(&lines, "inline"), ["inline calc/k"], "{lines:?}");
}

#[test]
fn a_refresh_that_changes_the_winner_sends_it_flagged_and_one_that_takes_it_back_sends_none() {
    let gadget = ScriptedGadget::new(
        "r",
        vec![
            offering("r", "first", 500),
            offering("r", "second", 500),
            taking_back(),
        ],
    );
    let (host, _, _) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("r")));
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("r")));

    let lines = messages_of(&received);
    assert_eq!(
        only(&lines, "inline"),
        [
            "inline r/first",
            "inline r/second (refreshed)",
            "inline none"
        ],
        "{lines:?}"
    );
}

#[test]
fn a_refresh_with_the_same_inline_sends_nothing() {
    let gadget = ScriptedGadget::new("r", vec![offering("r", "k", 500)]);
    let (host, _, _) = inline_host(vec![(gadget, GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("r")));
    assert_eq!(only(&messages_of(&received), "inline"), ["inline r/k"]);
}

#[test]
fn a_refresh_answer_without_rows_still_updates_the_inline() {
    let gadget = ScriptedGadget::new("r", vec![offering("r", "a", 500), offering("r", "b", 500)]);
    let (host, _, _) = inline_host(vec![(gadget, GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("r")));
    let lines = messages_of(&received);
    assert_eq!(
        only(&lines, "inline").last().map(String::as_str),
        Some("inline r/b (refreshed)")
    );
    assert!(
        only(&lines, "refreshed").is_empty(),
        "no rows tree, no rows batch: {lines:?}"
    );
}

#[test]
fn a_refused_inline_costs_a_note_once_per_two_seconds_and_never_the_rows() {
    let refused = || GadgetResponse::WithInline {
        inline: InlineAnswer::Refused("an inline view needs a title that shows something".into()),
        results: Some(vec![entry_of("row")]),
    };
    let (host, clock, _) = inline_host(vec![(
        ScriptedGadget::new("calc", vec![refused()]),
        GadgetSourceKind::User,
    )]);

    let (_, first) = search_messages(&host, "a");
    assert!(first.contains(&"results row".to_owned()), "{first:?}");
    assert_eq!(
        only(&first, "note"),
        ["note calc an inline view needs a title that shows something"]
    );

    let (_, second) = search_messages(&host, "ab");
    assert!(
        only(&second, "note").is_empty(),
        "inside the window: {second:?}"
    );
    assert!(second.contains(&"results row".to_owned()));

    clock.advance(std::time::Duration::from_secs(2));
    let (_, third) = search_messages(&host, "abc");
    assert_eq!(only(&third, "note").len(), 1, "{third:?}");
}

#[test]
fn running_the_inline_hands_its_command_to_the_gadget_that_drew_it() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
    let (host, _, services) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    host.execute_inline(
        &gid("calc"),
        "answer",
        serial,
        Slot::Primary,
        None,
        &*services,
    )
    .expect("runs");

    assert_eq!(gadget.ran(), ["calc-run"]);
}

#[test]
fn an_inline_that_is_not_the_one_on_screen_runs_nothing() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
    let (host, _, services) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    for (key, serial, slot) in [
        ("answer", serial + 1, Slot::Primary),
        ("other", serial, Slot::Primary),
        ("answer", serial, Slot::Secondary),
    ] {
        let effects = host
            .execute_inline(&gid("calc"), key, serial, slot, None, &*services)
            .expect("a stale inline is dropped quietly");
        assert!(effects.is_empty());
    }
    assert!(gadget.ran().is_empty());

    // A new search drops the inline of the old one.
    let _ = search_messages(&host, "qq");
    host.execute_inline(
        &gid("calc"),
        "answer",
        serial,
        Slot::Primary,
        None,
        &*services,
    )
    .expect("dropped quietly");
    assert!(
        gadget.ran().is_empty(),
        "the serial belongs to the earlier search"
    );
}

#[test]
fn a_withdrawn_inline_runs_nothing_for_a_key_press_still_on_its_way() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900), taking_back()]);
    let (host, _, services) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("calc")));
    assert_eq!(
        only(&messages_of(&received), "inline")
            .last()
            .map(String::as_str),
        Some("inline none")
    );
    let effects = host
        .execute_inline(
            &gid("calc"),
            "answer",
            serial,
            Slot::Primary,
            None,
            &*services,
        )
        .expect("a withdrawn inline is dropped quietly");

    assert!(effects.is_empty());
    assert!(gadget.ran().is_empty(), "{:?}", gadget.ran());
}

/// A sink that notes, for each inline message, whether `host` held its
/// inline lock while the message went out.
fn lock_watching_sink(host: &Arc<GadgetHost>) -> (Arc<dyn ResultSink>, Arc<Mutex<Vec<String>>>) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = Arc::clone(&seen);
    let host = Arc::downgrade(host);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            if let SearchMessage::Inline(view) = &message
                && let Some(host) = host.upgrade()
            {
                let held = matches!(
                    host.inline.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                );
                let name = view
                    .as_ref()
                    .map_or("none".to_owned(), |view| view.offer.key.clone());
                kept.lock()
                    .expect("not poisoned")
                    .push(format!("{name} {}", if held { "held" } else { "free" }));
            }
            Ok(())
        },
    );
    (sink, seen)
}

/// Two answers that pick winners one after the other must reach the
/// launcher in that order, or it shows a view the host no longer
/// holds. Each message goes out under the lock that picked it, so a
/// later pick waits for the earlier send.
#[test]
fn every_inline_message_goes_out_under_the_lock_that_picked_it() {
    let refreshed = ScriptedGadget::new(
        "r",
        vec![offering("r", "first", 500), offering("r", "second", 500)],
    );
    let prefixed = ScriptedGadget::with_prefix("p", "=", vec![offering("p", "sum", 900)]);
    let (host, _, _) = inline_host(vec![
        (refreshed, GadgetSourceKind::User),
        (prefixed, GadgetSourceKind::User),
    ]);
    let (sink, seen) = lock_watching_sink(&host);

    torchsnap_base::runtime::block_on(host.search("q", Arc::clone(&sink)));
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("r")));
    torchsnap_base::runtime::block_on(host.search("=1", Arc::clone(&sink)));
    torchsnap_base::runtime::block_on(host.search("=", Arc::clone(&sink)));

    let seen = seen.lock().expect("not poisoned").clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|line| line.ends_with(" held")), "{seen:?}");
}

// ---- an inline view whose gadget stops --------------------

/// [`inline_host`] whose gadgets also hold a place in the start
/// order, as gadgets that started do.
fn started_inline_host(
    gadgets: Vec<(Arc<ScriptedGadget>, GadgetSourceKind)>,
) -> (Arc<GadgetHost>, Arc<RecordingHost>) {
    let (host, _, services) = inline_host(gadgets);
    for slot in &host.slots {
        slot.note_start();
    }
    (host, services)
}

fn last_inline(received: &Received) -> Option<String> {
    only(&messages_of(received), "inline").last().cloned()
}

#[test]
fn turning_off_the_gadget_whose_inline_shows_brings_up_the_next_offer() {
    let first = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, services) = started_inline_host(vec![
        (Arc::clone(&first), GadgetSourceKind::User),
        (
            ScriptedGadget::new("b", vec![offering("b", "k", 400)]),
            GadgetSourceKind::User,
        ),
    ]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");
    assert_eq!(last_inline(&received).as_deref(), Some("inline a/k"));

    host.handle_setting_changed("enabled.a", serde_json::json!(false));

    assert_eq!(
        last_inline(&received).as_deref(),
        Some("inline b/k (refreshed)")
    );
    host.execute_inline(&gid("a"), "k", serial, Slot::Primary, None, &*services)
        .expect("a withdrawn inline is dropped quietly");
    assert!(first.ran().is_empty(), "{:?}", first.ran());
}

#[test]
fn a_crashed_gadgets_inline_leaves_the_screen() {
    let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");

    assert!(gadget.crash(), "the crash turns the gadget off");
    // The crash hook's write of the switch comes back from the store.
    host.handle_setting_changed("enabled.a", serde_json::json!(false));

    assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
}

#[test]
fn an_answer_that_arrives_after_its_gadget_stopped_offers_nothing() {
    let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (entered, release) = gadget.hold_next_search();
    let (sink, received, _arrived) = collecting_sink();
    let searching = Arc::clone(&host);
    let search = std::thread::spawn(move || {
        torchsnap_base::runtime::block_on(searching.search("q", sink));
    });
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the search reaches the gadget");

    host.handle_setting_changed("enabled.a", serde_json::json!(false));
    release.send(()).expect("the search waits");
    search.join().expect("the search does not panic");

    let lines = messages_of(&received);
    assert!(
        !lines.iter().any(|line| line.starts_with("inline a/")),
        "{lines:?}"
    );
}

#[test]
fn withdrawing_after_the_search_ended_sends_nothing() {
    let (host, _) = started_inline_host(vec![(
        ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
        GadgetSourceKind::User,
    )]);
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search("q", Arc::clone(&sink)));
    host.end_search(&sink);
    let sent = messages_of(&received);

    host.handle_setting_changed("enabled.a", serde_json::json!(false));

    assert_eq!(messages_of(&received), sent);
}

#[test]
fn a_withdrawal_into_a_closed_sink_ends_the_search() {
    let (host, _) = started_inline_host(vec![
        (
            ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
            GadgetSourceKind::User,
        ),
        (
            ScriptedGadget::new("b", vec![offering("b", "k", 400)]),
            GadgetSourceKind::User,
        ),
    ]);
    let open = Arc::new(AtomicBool::new(true));
    let still_open = Arc::clone(&open);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            if still_open.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err(torchsnap_gadget_services::host_api::sinks::SinkClosed)
            }
        },
    );
    torchsnap_base::runtime::block_on(host.search("q", sink));
    assert!(
        host.refresh.ticket(&gid("b")).is_some(),
        "the search is on screen"
    );
    open.store(false, Ordering::SeqCst);

    host.handle_setting_changed("enabled.a", serde_json::json!(false));

    assert!(host.refresh.ticket(&gid("b")).is_none(), "the search ended");
}

#[test]
fn a_host_that_is_gone_withdraws_nothing() {
    let (host, _) = started_inline_host(vec![(
        ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
        GadgetSourceKind::User,
    )]);
    let (received, _) = search_messages(&host, "q");
    let sent = messages_of(&received);
    let hub = Arc::clone(&host.refresh);
    drop(host);

    hub.withdraw(&gid("a"));

    assert_eq!(messages_of(&received), sent);
}

/// A gadget that offers an inline view to every search, and whose
/// `enable()` waits for the test and then fails.
struct FailingStart {
    entered: Mutex<std::sync::mpsc::Sender<()>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    ran: Arc<Mutex<Vec<String>>>,
}

impl ErasedSearch for FailingStart {
    fn search(&self, _query: &str, _prefix: Option<&str>) -> Option<GadgetResponse> {
        Some(offering("failing", "k", 900))
    }

    fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
        self.ran
            .lock()
            .expect("not poisoned")
            .push(command.to_owned());
        Ok(NativeOutcome::none())
    }
}

impl Gadget for FailingStart {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("failing"));
        &ID
    }

    fn enable(&self) -> anyhow::Result<()> {
        torchsnap_base::best_effort::discard(
            self.entered.lock().expect("not poisoned").send(()),
            "the test listens",
        );
        self.release
            .lock()
            .expect("not poisoned")
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the test releases the start");
        anyhow::bail!("the start fails")
    }
}

#[test]
fn an_inline_offered_during_a_start_that_fails_leaves_the_screen() {
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let ran: Arc<Mutex<Vec<String>>> = Arc::default();
    let mut fixture = fixture();
    fixture.add_gadget_of_kind(
        Arc::new(FailingStart {
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
            ran: Arc::clone(&ran),
        }),
        GadgetSourceKind::User,
    );
    let services = Arc::clone(&fixture.services);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    let starting = Arc::clone(&host);
    let start = std::thread::spawn(move || starting.slots[0].start());
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the start began");

    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("the starting gadget offered");
    release.send(()).expect("the start waits");
    start.join().expect("the start does not panic");

    assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
    host.execute_inline(
        &gid("failing"),
        "k",
        serial,
        Slot::Primary,
        None,
        &*services,
    )
    .expect("a withdrawn inline is dropped quietly");
    assert!(ran.lock().expect("not poisoned").is_empty());
}

fn last_inline_serial(received: &Received) -> Option<u64> {
    received
        .lock()
        .expect("not poisoned")
        .iter()
        .rev()
        .find_map(|message| match message {
            SearchMessage::Inline(Some(view)) => Some(view.serial),
            _ => None,
        })
}

#[test]
fn a_refresh_into_a_closed_sink_ends_the_search() {
    let mut fixture = fixture();
    let (gadget, _sink_slot) = RefreshGadget::new();
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    let open = Arc::new(AtomicBool::new(true));
    let still_open = Arc::clone(&open);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            if still_open.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err(torchsnap_gadget_services::host_api::sinks::SinkClosed)
            }
        },
    );
    torchsnap_base::runtime::block_on(host.search("r:weather", sink));
    open.store(false, Ordering::SeqCst);

    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));
    torchsnap_base::runtime::block_on(host.refresh_run(&gid("refresher")));

    assert_eq!(gadget.calls(), 2, "the second refresh finds no search");
}

#[test]
fn a_rerun_query_effect_of_a_background_call_refreshes_and_goes_no_further() {
    let (_host, _gadget, sink_slot, _sink, received, arrived, services) =
        refreshing_host("r:weather");
    arrived.try_iter().for_each(drop);
    let effect_sink = sink_slot
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    effect_sink.apply(&gid("refresher"), None, vec![Effect::RerunQuery]);

    arrived
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh arrives");
    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
    assert!(
        !services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "{:?}",
        services.calls()
    );
}

#[test]
fn a_refresh_asked_while_the_gadget_answers_a_keystroke_arrives_after_the_keystroke_batch() {
    let mut fixture = fixture();
    let (gadget, sink_slot) = RefreshGadget::new();
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let context = fixture.context();
    fixture.host.initialize_and_start(context);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    // The refresh starts on a runtime task of its own, so only a held
    // search shows whether it may start before the search sent `Done`.
    let (sink, received, arrived) =
        sink_that_waits_at_the_inline_word(std::time::Duration::from_millis(500));
    let (entered, release) = gadget.hold_next_search();
    let searching = {
        let host = Arc::clone(&host);
        let sink = Arc::clone(&sink);
        std::thread::spawn(move || {
            torchsnap_base::runtime::block_on(host.search("r:weather", sink))
        })
    };
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the keystroke search started");
    let effect_sink = sink_slot
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    effect_sink.apply(&gid("refresher"), None, vec![Effect::RerunQuery]);
    release.send(()).expect("the search waits");
    searching.join().expect("the search ends");
    while titles(&received).len() < 3 {
        arrived
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh arrives");
    }

    assert_eq!(
        titles(&received),
        ["results answer 1", "done", "refreshed refresher answer 2"]
    );
}

#[test]
fn an_action_that_asks_for_a_refresh_refreshes() {
    let (host, _gadget, _sink_slot, _sink, received, arrived, services) =
        refreshing_host("r:weather");
    arrived.try_iter().for_each(drop);
    host.slots[0].gadget.set_effect_sink(Arc::new(ServicesSink {
        services: Arc::clone(&services) as Arc<dyn HostServices>,
        problems: Arc::clone(&host.problem_notes),
        refresh: Arc::clone(&host.refresh),
        console: host.console().clone(),
    }));

    let leftover = apply_effects(
        &*services,
        &host.problem_notes,
        &host.refresh,
        &Collector::new(false).log(),
        &gid("refresher"),
        EntryPoint::Result,
        vec![Effect::RerunQuery],
    );

    assert!(leftover.is_empty(), "the launcher has nothing to do");
    arrived
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh arrives");
    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
}

#[test]
fn a_shortcut_that_asks_for_a_refresh_refreshes() {
    let (host, _gadget, _sink_slot, _sink, received, arrived, services) =
        refreshing_host("r:weather");
    arrived.try_iter().for_each(drop);

    let leftover = apply_effects(
        &*services,
        &host.problem_notes,
        &host.refresh,
        &Collector::new(false).log(),
        &gid("refresher"),
        EntryPoint::Shortcut,
        vec![Effect::RerunQuery],
    );

    assert!(leftover.is_empty(), "no launcher is open for a shortcut");
    arrived
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh arrives");
    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
}

// -------------------------------------------------------
// Effects of an executed action
// -------------------------------------------------------

/// Run the primary action of an entry of a gadget that answers
/// with `outcome`. Returns the calls the host services saw, the
/// effects the launcher receives and the records written.
fn execute_with(
    outcome: NativeOutcome,
) -> (
    Vec<String>,
    Vec<Effect>,
    Vec<Arc<torchsnap_base::console::Record>>,
) {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(
        MockGadget::new("gadget-a").with_execute_response(outcome),
    ));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = EntryActions {
        primary: Some(Action::labeled("Do", "do-it".to_string())),
        ..EntryActions::new()
    };
    fixture
        .host
        .entry_store
        .insert(generation, &gid("gadget-a"), &[entry]);

    let effects = fixture
        .host
        .execute(
            &address("gadget-a", "e1"),
            Slot::Primary,
            None,
            &*fixture.services,
        )
        .expect("executes");
    // The collector's first record announces the console itself.
    let records = collector.records().into_iter().skip(1).collect();
    (fixture.services.calls(), effects, records)
}

fn outcome_of(effects: Vec<Effect>) -> NativeOutcome {
    NativeOutcome {
        effects,
        host: None,
        op: None,
    }
}

fn open_view(view: &str) -> Effect {
    Effect::OpenView(ViewRequest::named(view))
}

/// Assert that exactly one warn about `gadget-a` names `effect` and
/// `entry_point`.
fn assert_one_drop_warn(
    records: &[Arc<torchsnap_base::console::Record>],
    effect: &str,
    entry_point: &str,
) {
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.effect");
    assert!(
        records[0].message.contains(effect) && records[0].message.contains(entry_point),
        "{}",
        records[0].message
    );
}

/// Execute `slot` of the entry `item_id` of `gadget-a`, a row with a
/// primary and an open-settings action, and return the records written.
fn records_of_executing(item_id: &str, slot: Slot) -> Vec<Arc<torchsnap_base::console::Record>> {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry(item_id, 1);
    entry.actions = EntryActions {
        open_settings: Some(Action::unlabeled("settings".to_string())),
        ..EntryActions::new().primary("Do", "do-it".to_string())
    };
    fixture
        .host
        .entry_store
        .insert(generation, &gid("gadget-a"), &[entry]);
    fixture
        .host
        .execute(
            &address("gadget-a", item_id),
            slot,
            None,
            &*fixture.services,
        )
        .expect("executes");
    collector.records().into_iter().skip(1).collect()
}

#[test]
fn running_a_row_in_the_prefix_of_the_views_warns_that_it_is_not_recorded() {
    let records = records_of_executing("view:picker:a", Slot::Primary);

    let warns: Vec<_> = records
        .iter()
        .filter(|record| record.message.contains("not recorded for frecency"))
        .collect();
    assert_eq!(warns.len(), 1, "{records:#?}");
    assert_eq!(warns[0].level, torchsnap_base::console::Level::Warn);
}

// Opening the settings of a row inspects it and records no use, so the
// note that the row is not recorded would describe something that did
// not happen.
#[test]
fn opening_the_settings_of_a_row_in_the_prefix_of_the_views_warns_of_nothing() {
    let records = records_of_executing("view:picker:a", Slot::OpenSettings);

    assert!(
        records
            .iter()
            .all(|record| !record.message.contains("not recorded for frecency")),
        "{records:#?}"
    );
}

#[test]
fn executing_an_entry_that_is_not_in_the_store_writes_one_error_about_the_gadget() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());

    let effects = fixture
        .host
        .execute(
            &address("gadget-a", "missing"),
            Slot::Primary,
            None,
            &*fixture.services,
        )
        .expect("executes");

    assert_eq!(effects, []);
    let records: Vec<_> = collector.records().into_iter().skip(1).collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.execute");
    assert!(
        records[0].message.contains("'missing'"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_quit_outcome_quits_the_host_and_dismisses_the_launcher() {
    let (calls, effects, records) = execute_with(NativeOutcome::quit());

    assert_eq!(calls, vec!["quit"]);
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_show_settings_outcome_opens_settings_without_a_section() {
    let (calls, effects, _) = execute_with(NativeOutcome::show_settings());

    assert_eq!(calls, vec!["show_settings None"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

#[test]
fn a_check_for_updates_outcome_starts_an_update_check() {
    let (calls, effects, _) = execute_with(NativeOutcome::check_for_updates());

    assert_eq!(calls, vec!["check_for_updates"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

#[test]
fn a_show_devtools_outcome_opens_the_developer_tools() {
    let (calls, effects, _) = execute_with(NativeOutcome::show_devtools());

    assert_eq!(calls, vec!["show_devtools"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

#[test]
fn an_open_settings_effect_opens_the_section_of_the_gadget_and_dismisses() {
    let (calls, effects, records) = execute_with(NativeOutcome::open_settings());

    assert_eq!(calls, vec!["show_settings Some(\"gadget-a\")"]);
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_dismiss_outcome_asks_nothing_of_the_host() {
    let (calls, effects, records) = execute_with(NativeOutcome::dismiss());

    assert!(calls.is_empty());
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn an_outcome_without_effects_reaches_the_launcher_as_an_empty_list() {
    let (calls, effects, records) = execute_with(NativeOutcome::none());

    assert!(calls.is_empty());
    assert_eq!(effects, []);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_result_action_keeps_open_view_and_show_message_for_the_launcher() {
    for kept in [
        vec![open_view("history")],
        vec![Effect::ShowMessage("done".into())],
    ] {
        let (calls, effects, records) = execute_with(outcome_of(kept.clone()));

        assert!(calls.is_empty());
        assert_eq!(effects, kept);
        assert_eq!(records.len(), 0, "{records:#?}");
    }
}

#[test]
fn many_messages_of_a_result_action_reach_the_launcher_as_the_first_with_one_record() {
    let mut answer = vec![Effect::ShowMessage("first".into())];
    answer.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 999));

    let (_, effects, records) = execute_with(outcome_of(answer));

    assert_eq!(effects, [Effect::ShowMessage("first".into())]);
    assert_one_drop_warn(&records, "show-message", "result");
    assert!(records[0].message.contains("999"), "{}", records[0].message);
}

#[test]
fn a_message_beside_a_dismiss_or_a_view_is_dropped_with_one_record() {
    let message = || Effect::ShowMessage("lost".into());
    for (answer, launcher_gets) in [
        (vec![message(), Effect::Dismiss], vec![Effect::Dismiss]),
        (vec![Effect::Dismiss, message()], vec![Effect::Dismiss]),
        (vec![open_view("v"), message()], vec![open_view("v")]),
        (vec![message(), Effect::OpenSettings], vec![Effect::Dismiss]),
    ] {
        let (_, effects, records) = execute_with(outcome_of(answer.clone()));

        assert_eq!(effects, launcher_gets, "{answer:?}");
        assert_one_drop_warn(&records, "show-message", "result");
    }
}

#[test]
fn a_result_action_drops_each_effect_it_cannot_honour_with_one_warn() {
    for effect in [
        Effect::CloseView,
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ] {
        let name = effect.name();
        let (calls, effects, records) = execute_with(outcome_of(vec![effect]));

        assert!(calls.is_empty(), "{name}");
        assert_eq!(effects, [], "{name}");
        assert_one_drop_warn(&records, name, "result");
    }
}

#[test]
fn a_result_action_keeps_the_order_of_what_it_keeps() {
    let (_, effects, records) = execute_with(outcome_of(vec![
        open_view("v"),
        Effect::CloseView,
        Effect::Dismiss,
    ]));

    assert_eq!(effects, [open_view("v"), Effect::Dismiss]);
    assert_one_drop_warn(&records, "close", "result");
}

#[test]
fn the_drop_records_of_a_result_action_join_the_operation_of_the_call_that_answered() {
    let call = Collector::new(true).log().op("gadget.update");
    let op = call.id();
    assert!(op.is_some(), "an enabled console numbers its operations");
    let mut outcome = outcome_of(vec![Effect::CloseView]);
    outcome.op = op;

    let (_, _, records) = execute_with(outcome);

    let drops: Vec<_> = records
        .iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    assert_eq!(drops.len(), 1, "{drops:?}");
    assert_eq!(drops[0].op, op);
}

#[test]
fn the_host_share_runs_before_the_effects_and_both_reach_their_targets() {
    let outcome = NativeOutcome {
        effects: Vec::new(),
        host: Some(HostEffect::ShowDevtools),
        op: None,
    };
    let (calls, effects, _) = execute_with(outcome);

    assert_eq!(calls, vec!["show_devtools"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

// -------------------------------------------------------
// Shortcut registration
// -------------------------------------------------------

fn registered_keys(services: &RecordingHost) -> Vec<String> {
    services
        .registrations
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}

fn press(services: &RecordingHost, key: &str) {
    let on_press = services
        .registrations
        .lock()
        .expect("not poisoned")
        .iter()
        .find(|(registered, _)| registered == key)
        .map(|(_, on_press)| Arc::clone(on_press))
        .unwrap_or_else(|| panic!("{key} is registered"));
    on_press();
}

#[test]
fn the_launcher_and_active_gadget_shortcuts_are_registered_and_announced() {
    let mut fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));

    fixture.host.register_all_shortcuts(&fixture.services());

    assert_eq!(
        registered_keys(&fixture.services),
        vec!["global_shortcut", "gadgets.things.openShortcut"]
    );
    assert_eq!(
        fixture.services.calls(),
        vec!["emit ShortcutProblemsChanged"]
    );
    assert!(fixture.host.shortcut_problems().is_empty());
}

#[test]
fn a_gadget_that_is_switched_off_registers_no_shortcut() {
    let mut fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));
    fixture.host.slots[0]
        .enabled
        .store(false, Ordering::Relaxed);

    fixture.host.register_all_shortcuts(&fixture.services());

    assert_eq!(registered_keys(&fixture.services), vec!["global_shortcut"]);
}

#[test]
fn pressing_the_launcher_shortcut_calls_the_launcher_hook() {
    let fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    fixture.host.register_all_shortcuts(&fixture.services());

    press(&fixture.services, LAUNCHER_SETTINGS_KEY);

    assert!(
        fixture
            .services
            .calls()
            .contains(&"on_launcher_shortcut".to_string())
    );
}

/// Press the shortcut of a gadget that answers with `outcome`.
/// Returns the calls the host services saw and the records written.
fn press_shortcut_answering(
    outcome: NativeOutcome,
) -> (Vec<String>, Vec<Arc<torchsnap_base::console::Record>>) {
    let (calls, records, _fixture) = press_shortcut_answering_in(outcome);
    (calls, records)
}

/// [`press_shortcut_answering`], and the fixture the press ran in.
fn press_shortcut_answering_in(
    outcome: NativeOutcome,
) -> (
    Vec<String>,
    Vec<Arc<torchsnap_base::console::Record>>,
    Fixture,
) {
    press_shortcut_answering_after(outcome, |_| {})
}

/// [`press_shortcut_answering_in`] with `prepare` run on the host
/// before the press.
fn press_shortcut_answering_after(
    outcome: NativeOutcome,
    prepare: impl FnOnce(&Fixture),
) -> (
    Vec<String>,
    Vec<Arc<torchsnap_base::console::Record>>,
    Fixture,
) {
    let mut fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(Some(outcome)),
    }));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    fixture.host.register_all_shortcuts(&fixture.services());
    prepare(&fixture);

    press(&fixture.services, "gadgets.things.openShortcut");

    let records = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    (fixture.services.calls(), records, fixture)
}

#[test]
fn a_gadget_shortcut_that_asks_for_a_view_shows_the_launcher_on_it() {
    let (calls, records) = press_shortcut_answering(outcome_of(vec![open_view("main")]));

    assert!(
        calls.contains(&"show_view things main None None".to_string()),
        "{calls:?}"
    );
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_shortcuts_view_keeps_the_argument_and_the_query_it_asked_for() {
    let request = Effect::OpenView(
        torchsnap_gadget_services::host_api::commands::types::ViewRequest::named("main")
            .argument("h7")
            .query("2+"),
    );
    let (calls, _) = press_shortcut_answering(outcome_of(vec![request]));

    assert!(
        calls.contains(&r#"show_view things main Some("h7") Some("2+")"#.to_string()),
        "{calls:?}"
    );
}

#[test]
fn a_gadget_shortcut_without_effects_leaves_the_launcher_alone() {
    let (calls, records) = press_shortcut_answering(NativeOutcome::none());

    assert_eq!(calls, vec!["emit ShortcutProblemsChanged"]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

/// A host with one [`ShortcutGadget`], whose shortcut opens a view, and
/// the console of that host.
fn fixture_with_a_shortcut() -> (Fixture, Collector) {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(Some(outcome_of(vec![open_view("main")]))),
    }));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    (fixture, collector)
}

fn trigger_lines(collector: &Collector) -> Vec<Arc<torchsnap_base::console::Record>> {
    let mut records = collector.records();
    records.retain(|record| record.target == "shortcuts.trigger");
    records
}

#[test]
fn a_shortcut_triggered_by_name_does_what_its_key_press_does() {
    let (fixture, collector) = fixture_with_a_shortcut();

    fixture
        .host
        .trigger_shortcut(&*fixture.services(), "things", "open");

    assert_eq!(
        fixture.services.calls(),
        ["show_view things main None None"]
    );
    assert!(trigger_lines(&collector).is_empty());
}

#[test]
fn a_name_no_active_gadget_has_is_reported_once_and_does_nothing() {
    let unknown = |gadget: &str, shortcut: &str, active: bool| {
        let (fixture, collector) = fixture_with_a_shortcut();
        fixture.host.slots[0]
            .enabled
            .store(active, Ordering::Relaxed);
        fixture
            .host
            .trigger_shortcut(&*fixture.services(), gadget, shortcut);
        assert!(fixture.services.calls().is_empty());
        let records = trigger_lines(&collector);
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
        records[0].message.clone()
    };

    assert_eq!(
        unknown("others", "open", true),
        r#"Nothing to trigger: no active gadget "others" has a shortcut "open""#
    );
    assert_eq!(
        unknown("things", "close", true),
        r#"Nothing to trigger: no active gadget "things" has a shortcut "close""#
    );
    assert_eq!(
        unknown("things", "open", false),
        r#"Nothing to trigger: no active gadget "things" has a shortcut "open""#
    );
}

#[test]
fn a_gadget_shortcut_carries_out_the_host_effect_its_outcome_asks_for() {
    for (outcome, effect) in [
        (NativeOutcome::quit(), "quit"),
        (NativeOutcome::show_settings(), "show_settings None"),
        (
            NativeOutcome::open_settings(),
            "show_settings Some(\"things\")",
        ),
        (NativeOutcome::show_devtools(), "show_devtools"),
        (NativeOutcome::check_for_updates(), "check_for_updates"),
    ] {
        let (calls, records) = press_shortcut_answering(outcome);

        assert_eq!(
            calls,
            vec![
                "emit ShortcutProblemsChanged".to_string(),
                effect.to_string()
            ],
        );
        assert_eq!(records.len(), 0, "{effect}: {records:#?}");
    }
}

#[test]
fn a_gadget_shortcut_drops_the_effects_that_need_a_launcher_with_one_warn_each() {
    for effect in [
        Effect::Dismiss,
        Effect::CloseView,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ] {
        let name = effect.name();
        let (calls, records) = press_shortcut_answering(outcome_of(vec![effect]));

        assert_eq!(calls, vec!["emit ShortcutProblemsChanged"], "{name}");
        assert_eq!(records.len(), 1, "{name}: {records:#?}");
        assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
        assert_eq!(records[0].gadget.as_deref(), Some("things"));
        assert!(
            records[0].message.contains(name) && records[0].message.contains("shortcut"),
            "{}",
            records[0].message
        );
    }
}

#[test]
fn a_thousand_repeats_of_a_dropped_effect_write_one_warn_with_the_count() {
    let (calls, records) = press_shortcut_answering(outcome_of(vec![Effect::CloseView; 1_000]));

    assert_eq!(calls, vec!["emit ShortcutProblemsChanged"]);
    assert_eq!(records.len(), 1, "{} records", records.len());
    assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
    assert!(
        records[0].message.contains("1000") && records[0].message.contains("close"),
        "{}",
        records[0].message
    );
}

#[test]
fn different_dropped_effects_write_one_warn_each_in_the_order_they_came() {
    let (_, records) = press_shortcut_answering(outcome_of(vec![
        Effect::CloseView,
        Effect::ShowMessage("a".into()),
        Effect::CloseView,
        Effect::ShowMessage("b".into()),
        Effect::CloseView,
    ]));

    assert_eq!(records.len(), 2, "{records:#?}");
    assert!(records[0].message.contains("3") && records[0].message.contains("close"));
    assert!(
        records[1].message.contains("2") && records[1].message.contains("show-message"),
        "{}",
        records[1].message
    );
}

#[test]
fn a_failing_gadget_shortcut_handler_does_not_reach_the_host() {
    let mut fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));
    fixture.host.register_all_shortcuts(&fixture.services());

    press(&fixture.services, "gadgets.things.openShortcut");

    assert_eq!(
        fixture.services.calls(),
        vec!["emit ShortcutProblemsChanged"]
    );
}

#[test]
fn a_combo_the_services_refuse_becomes_a_rejected_problem_for_its_key() {
    let mut fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .insert(
            "gadgets.things.openShortcut".to_string(),
            "held by another app".to_string(),
        );

    fixture.host.register_all_shortcuts(&fixture.services());

    assert_eq!(registered_keys(&fixture.services), vec!["global_shortcut"]);
    assert!(matches!(
        fixture
            .host
            .shortcut_problems()
            .get("gadgets.things.openShortcut"),
        Some(ShortcutProblem::Rejected { error }) if error.to_string() == "held by another app"
    ));
}

#[test]
fn a_missing_or_invalid_launcher_combo_is_a_problem_and_nothing_is_registered() {
    let fixture = fixture();

    fixture.host.register_all_shortcuts(&fixture.services());
    assert_eq!(
        fixture.host.shortcut_problems().get(LAUNCHER_SETTINGS_KEY),
        Some(&ShortcutProblem::Missing)
    );

    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("NotAKey+++"));
    fixture.host.register_all_shortcuts(&fixture.services());
    assert!(matches!(
        fixture.host.shortcut_problems().get(LAUNCHER_SETTINGS_KEY),
        Some(ShortcutProblem::Invalid { .. })
    ));
    assert!(registered_keys(&fixture.services).is_empty());
}

// -------------------------------------------------------
// Registration the host could not carry out, and the reactor
// -------------------------------------------------------

use torchsnap_gadget_services::host_api::host::testing::{RegisterBehaviour, RegisterScript};

/// A fixture with a launcher combo and one `ShortcutGadget` per id,
/// each with its own combo, so no two collide.
fn fixture_with_shortcuts(gadgets: &[(&'static str, &str)]) -> Fixture {
    let mut fixture = fixture();
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
    for (id, combo) in gadgets {
        fixture.store.set(
            &format!("gadgets.{id}.openShortcut"),
            serde_json::json!(combo),
        );
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid(id),
            on_press: Mutex::new(None),
        }));
    }
    fixture
}

fn script(fixture: &Fixture, script: impl Fn(usize) -> RegisterBehaviour + Send + Sync + 'static) {
    let script: RegisterScript = Arc::new(script);
    *fixture
        .services
        .register_script
        .lock()
        .expect("not poisoned") = Some(script);
}

fn rejection(fixture: &Fixture, key: &str) -> Option<String> {
    match fixture.host.shortcut_problems().remove(key) {
        Some(ShortcutProblem::Rejected { error }) => Some(error.to_string()),
        _ => None,
    }
}

fn current_thread_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime builds")
}

/// The pieces of a reactor test: the host and its services behind
/// `Arc`s, and the channel the test owns, so that dropping the sender
/// ends the loop.
struct Reactor {
    host: Arc<GadgetHost>,
    services: Arc<dyn HostServices>,
    signals: mpsc::Sender<()>,
    receiver: mpsc::Receiver<()>,
}

fn reactor_of(fixture: Fixture) -> (Reactor, Arc<RecordingHost>) {
    let (signals, receiver) = mpsc::channel(1);
    let services = fixture.services();
    let recording = Arc::clone(&fixture.services);
    (
        Reactor {
            host: Arc::new(fixture.host),
            services,
            signals,
            receiver,
        },
        recording,
    )
}

#[test]
fn the_reactor_does_not_starve_other_tasks_while_registering() {
    let fixture = fixture_with_shortcuts(&[]);
    let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
    let entered = Mutex::new(Some(entered));
    let recorded = Arc::clone(&order);
    script(&fixture, move |_| {
        recorded.lock().expect("not poisoned").push("registering");
        if let Some(entered) = entered.lock().expect("not poisoned").take() {
            torchsnap_base::best_effort::discard(entered.send(()), "the test waits for it");
        }
        // The bound is a safety net: a reactor that blocks its only
        // thread here makes the wait run out instead of hanging.
        let released = gate
            .lock()
            .expect("not poisoned")
            .recv_timeout(std::time::Duration::from_secs(2))
            .is_ok();
        recorded.lock().expect("not poisoned").push(if released {
            "released"
        } else {
            "timed out"
        });
        RegisterBehaviour::Apply
    });
    let reactor = reactor_of(fixture).0;

    // The reactor and this future share the runtime's one thread. The
    // registration itself runs where `torchsnap_base::runtime::spawn_blocking`
    // puts it, on the process-wide runtime's pool.
    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(
            reactor.host,
            reactor.services,
            reactor.receiver,
        ));
        reactor.signals.send(()).await.expect("the reactor listens");
        entered_receiver.await.expect("the registration started");
        order.lock().expect("not poisoned").push("other ran");
        release.send(()).expect("the registration waits");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert_eq!(
        *order.lock().expect("not poisoned"),
        vec!["registering", "other ran", "released"]
    );
}

#[test]
fn an_unanswered_registration_keeps_what_did_not_change() {
    let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA"), ("b", "Alt+KeyB")]);
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .insert(
            "gadgets.a.openShortcut".to_string(),
            "held by another app".to_string(),
        );
    script(&fixture, |call| match call {
        0 => RegisterBehaviour::Apply,
        _ => RegisterBehaviour::Unanswered { applied: false },
    });
    fixture.host.register_all_shortcuts(&fixture.services());
    assert_eq!(
        rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
        Some("held by another app")
    );

    // The launcher combo changes and a gadget with a combo of its own
    // appears, then the host does not answer.
    fixture
        .store
        .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+KeyL"));
    let mut fixture = fixture;
    fixture
        .store
        .set("gadgets.c.openShortcut", serde_json::json!("Alt+KeyC"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("c"),
        on_press: Mutex::new(None),
    }));
    fixture.host.register_all_shortcuts(&fixture.services());

    assert_eq!(
        rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
        Some("held by another app"),
        "an unchanged key keeps the state it had"
    );
    assert_eq!(
        rejection(&fixture, "gadgets.b.openShortcut"),
        None,
        "an unchanged key that worked still does"
    );
    for changed in [LAUNCHER_SETTINGS_KEY, "gadgets.c.openShortcut"] {
        assert_eq!(
            rejection(&fixture, changed).as_deref(),
            Some("the app did not answer in time"),
            "{changed} was not registered"
        );
    }
    assert_eq!(
        fixture.services.calls(),
        vec![
            "emit ShortcutProblemsChanged",
            "emit ShortcutProblemsChanged"
        ]
    );
}

#[test]
fn a_planning_problem_survives_an_unanswered_registration() {
    let fixture = fixture_with_shortcuts(&[("a", "Alt+Space")]);
    script(&fixture, |_| RegisterBehaviour::Unanswered {
        applied: false,
    });

    fixture.host.register_all_shortcuts(&fixture.services());

    assert_eq!(
        fixture
            .host
            .shortcut_problems()
            .get("gadgets.a.openShortcut"),
        Some(&ShortcutProblem::TakenBy {
            label: LAUNCHER_SHORTCUT_LABEL.to_string()
        })
    );
}

#[test]
fn a_first_registration_that_is_not_answered_marks_every_requested_key() {
    let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA")]);
    script(&fixture, |_| RegisterBehaviour::Unanswered {
        applied: false,
    });

    fixture.host.register_all_shortcuts(&fixture.services());

    for key in [LAUNCHER_SETTINGS_KEY, "gadgets.a.openShortcut"] {
        assert_eq!(
            rejection(&fixture, key).as_deref(),
            Some("the app did not answer in time"),
            "{key}"
        );
    }
    assert_eq!(fixture.host.shortcut_problems().len(), 2);
}

#[test]
fn the_reactor_tries_once_more_after_an_unanswered_registration() {
    let fixture = fixture_with_shortcuts(&[]);
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .insert(
            LAUNCHER_SETTINGS_KEY.to_string(),
            "held by another app".to_string(),
        );
    script(&fixture, |call| match call {
        1 => RegisterBehaviour::Unanswered { applied: true },
        _ => RegisterBehaviour::Apply,
    });
    fixture.host.register_all_shortcuts(&fixture.services());
    assert!(rejection(&fixture, LAUNCHER_SETTINGS_KEY).is_some());
    // The OS lets go of the combo, and the next registration does not
    // answer in time although it registered.
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .clear();
    let (reactor, services) = reactor_of(fixture);
    let host = Arc::clone(&reactor.host);

    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(
            reactor.host,
            reactor.services,
            reactor.receiver,
        ));
        reactor.signals.send(()).await.expect("the reactor listens");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert!(host.shortcut_problems().is_empty(), "the retry settled it");
    assert_eq!(
        services
            .register_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        3
    );
    assert_eq!(
        services
            .registrations
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>(),
        vec![LAUNCHER_SETTINGS_KEY]
    );
}

#[test]
fn the_reactor_does_not_retry_a_retry() {
    let fixture = fixture_with_shortcuts(&[]);
    script(&fixture, |_| RegisterBehaviour::Unanswered {
        applied: false,
    });
    let (reactor, services) = reactor_of(fixture);

    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(
            reactor.host,
            reactor.services,
            reactor.receiver,
        ));
        reactor.signals.send(()).await.expect("the reactor listens");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert_eq!(
        services
            .register_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        2,
        "one round and one retry"
    );
}

#[test]
fn the_reactor_survives_a_registration_that_panics() {
    let fixture = fixture_with_shortcuts(&[]);
    let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
    let entered = Mutex::new(Some(entered));
    script(&fixture, move |call| {
        if call == 0 {
            if let Some(entered) = entered.lock().expect("not poisoned").take() {
                torchsnap_base::best_effort::discard(entered.send(()), "the test waits for it");
            }
            return RegisterBehaviour::Panic;
        }
        RegisterBehaviour::Apply
    });
    let (reactor, services) = reactor_of(fixture);

    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(
            reactor.host,
            reactor.services,
            reactor.receiver,
        ));
        reactor.signals.send(()).await.expect("the reactor listens");
        // The second signal comes while the first registration runs,
        // after the loop drained its queue, so it is a round of its own.
        entered_receiver.await.expect("the registration started");
        reactor.signals.send(()).await.expect("the reactor listens");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert_eq!(
        services
            .register_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        2
    );
    assert_eq!(
        services.registrations.lock().expect("not poisoned").len(),
        1
    );
}
