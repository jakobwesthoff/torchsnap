// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Registered gadgets: their start and their crash.

use crate::GadgetHost;
pub(super) use crate::search::prefixes::find_prefix_match;
use crate::test_support::host_fixture::registered_from;
use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::recording_gadget::wait_until;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ClipboardChange, ContentOrigin};
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

// =========================================================
// Crashes and starts of registered gadgets
// =========================================================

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
    let shown: Vec<String> = torchsnap_gadget_services::host_api::gadget_status::notes_of(
        &fixture.host.status,
        &gid("crasher"),
    )
    .into_iter()
    .map(|(_, text)| text)
    .collect();
    assert_eq!(shown, ["Its calls are slow"]);
}

#[test]
fn a_registered_gadget_that_crashes_is_off_noted_by_the_host_and_keeps_its_switch() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));

    probe.use_up_restarts();
    assert!(probe.crash("wasm trap: unreachable"));

    assert_eq!(
        fixture
            .host
            .status
            .crashes()
            .get("crasher")
            .map(String::as_str),
        Some("wasm trap: unreachable")
    );
    assert!(!fixture.host.slots.iter().any(|slot| slot.is_active()));
    assert_eq!(
        fixture.store.get("enabled.crasher"),
        Some(serde_json::json!(true))
    );
    assert!(fixture.host.status.enable_failures().is_empty());
}

/// A gadget that claims the prefix `!`, reports that its `enable()`
/// began, and ends it only when the test releases it.
struct GatedStart {
    id: GadgetId,
    entered: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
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

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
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
    let records = fixture.host.status();
    // A record says that its gadget starts and goes with the start.
    let started = |id: &str| !records.borrow().contains_key(&gid(id));
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.start_gadgets();
    let wait = std::time::Duration::from_secs(10);
    for _ in 0..2 {
        entered.recv_timeout(wait).expect("both starts began");
    }

    // The second gadget's start ends first.
    releases[1].send(()).expect("the start waits");
    wait_until("the second one runs", || started("second"));
    releases[0].send(()).expect("the start waits");
    wait_until("the first one runs", || started("first"));

    let (owner, _) = find_prefix_match(&host.slots, "!x").expect("someone owns it");
    assert_eq!(owner.id(), "first");
    host.disable_all();
}

#[test]
fn a_gadgets_slow_start_holds_up_no_other_setting() {
    let mut fixture = fixture();
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    fixture.add_gadget(Arc::new(GatedStart {
        id: gid("slow"),
        entered: std::sync::Mutex::new(entered_tx),
        release: std::sync::Mutex::new(release_rx),
    }));
    let store = Arc::clone(&fixture.store);
    let notifier = Arc::new(SettingsNotifier::new());
    let mut watch = notifier.watch_with_initial::<bool>("other.setting", serde_json::json!(false));
    let host = Arc::new(fixture.host);
    crate::settings_dispatch::spawn_settings_dispatch(&store, notifier, Arc::clone(&host));
    let wait = std::time::Duration::from_secs(10);
    store.set("enabled.slow", serde_json::json!(true));
    store.notify("enabled.slow");
    entered.recv_timeout(wait).expect("the start began");

    store.set("other.setting", serde_json::json!(true));
    store.notify("other.setting");

    // Far below the time the gate holds the start.
    let changed = torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(5), watch.changed()).await
    });
    assert_eq!(changed.expect("heard during the start"), Some(true));
    release.send(()).expect("the start waits");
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
fn started(mut fixture: Fixture) -> TestHost {
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.start_gadgets();
    TestHost {
        host,
        dir: fixture.dir,
    }
}

#[test]
fn the_profile_of_a_test_host_lives_as_long_as_the_host() {
    let fixture = fixture();
    let profile = fixture.dir.path().to_path_buf();

    let host = started(fixture);
    assert!(profile.exists(), "{}", profile.display());
    assert_eq!(host.dir.path(), profile);

    drop(host);
    assert!(!profile.exists(), "{}", profile.display());
}

#[test]
fn a_crashed_gadget_is_started_again_by_the_host() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));
    let _host = started(fixture);
    let wait = std::time::Duration::from_secs(10);
    probe
        .enabled
        .recv_timeout(wait)
        .expect("the launch starts it");

    assert!(!probe.crash("wasm trap: unreachable"));

    probe.enabled.recv_timeout(wait).expect("it starts again");
}

#[test]
fn a_gadget_that_crashed_is_started_again_when_the_host_starts_again() {
    let mut first = fixture();
    let crashed = register_crasher(&mut first);
    first.store.set("enabled.crasher", serde_json::json!(true));
    crashed.use_up_restarts();
    assert!(crashed.crash("wasm trap: unreachable"));

    // The next run reads the settings file, saved as any later change
    // would save it.
    let Fixture {
        dir, host, store, ..
    } = first;
    store.save().expect("the settings file can be written");
    drop((host, store));
    let mut second = fixture_in(dir);
    let again = register_crasher(&mut second);
    let _host = started(second);

    again
        .enabled
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the launch starts it again");
    again.use_up_restarts();
    assert!(
        again.crash("wasm trap: unreachable"),
        "four crashes turn it off in this run too"
    );
}

#[test]
fn a_retry_after_the_fourth_crash_starts_the_gadget_and_counts_from_zero() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));
    probe.use_up_restarts();
    assert!(probe.crash("wasm trap: unreachable"));

    fixture
        .host
        .retry_enable(&gid("crasher"))
        .expect("the switch is still on");

    assert_eq!(probe.enables(), 1);
    assert!(fixture.host.status.crashes().is_empty());
    for _ in 0..3 {
        assert!(
            !probe.crash("wasm trap: unreachable"),
            "it is started again"
        );
    }
    assert!(probe.crash("wasm trap: unreachable"));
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

#[test]
fn the_start_switches_on_the_gadgets_the_user_cannot_turn_off_and_no_other() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("fixed")));
    fixture.add_gadget(Arc::new(MockGadget::new("optional")));
    fixture.store.set("enabled.fixed", serde_json::json!(false));
    fixture
        .store
        .set("enabled.optional", serde_json::json!(false));
    fixture.host.set_always_on(vec![gid("fixed")]);

    let host = started(fixture);

    assert_eq!(
        host.store.get("enabled.fixed"),
        Some(serde_json::json!(true))
    );
    assert_eq!(
        host.store.get("enabled.optional"),
        Some(serde_json::json!(false))
    );
    let active: Vec<_> = host
        .slots
        .iter()
        .filter(|slot| slot.is_active())
        .map(|slot| slot.gadget.id().to_string())
        .collect();
    assert_eq!(active, ["fixed"]);
}

// ---- a gadget that hears of copies ----------------------

/// The committed fixture that reports what it hears of the clipboard.
const CLIPBOARD_FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../torchsnap-gadget-runtime/tests/fixtures/clipboard-watch-gadget"
);

/// Ends a test that hangs; never reached otherwise.
const HANGING: std::time::Duration = std::time::Duration::from_secs(10);

#[test]
fn a_crashed_gadget_that_was_started_again_hears_the_next_copy() {
    let source = DirectorySource::open(CLIPBOARD_FIXTURE).expect("the fixture opens");
    let (mut fixture, _collector) = registered_from(Arc::new(source));
    // Wires the sink that takes what the gadget reports.
    fixture.host.initialize();
    let services = Arc::clone(&fixture.services);
    let host = TestHost {
        host: Arc::new(fixture.host),
        dir: fixture.dir,
    };
    host.start_gadgets();
    assert!(services.wait_until_watching(true, HANGING));

    let copy = |text: &str| {
        services.copy(ClipboardChange {
            contents: vec![ClipContent::Text(text.to_owned())],
            origin: ContentOrigin::default(),
        });
    };
    let id = gid("clipboard-watch-gadget");
    let mut statuses = host.status.subscribe();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime");

    host.settings_action(&id, "trap", None)
        .expect("the action runs");
    copy("fatal");
    // The gadget reports each copy it takes. Until it was started again,
    // nobody subscribes, so the copy is made until one is heard of.
    let give_up = std::time::Instant::now() + HANGING;
    loop {
        copy("after");
        let heard = runtime.block_on(async {
            let reported = statuses.wait_for(|statuses| {
                statuses
                    .get(&id)
                    .is_some_and(|status| status.problem.as_deref() == Some("Text=after;"))
            });
            tokio::time::timeout(std::time::Duration::from_millis(50), reported)
                .await
                .is_ok()
        });
        if heard {
            break;
        }
        assert!(std::time::Instant::now() < give_up, "no copy was heard of");
    }
}
