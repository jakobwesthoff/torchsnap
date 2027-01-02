// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::GadgetHost;
use crate::search::prefixes::find_prefix_match;
use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::recording_gadget::wait_until;
use std::sync::Arc;
use torchsnap_base::settings::keys::ControlChannelEnabled;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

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
    let mut watch = notifier.watch_with_initial::<ControlChannelEnabled>(serde_json::json!(false));
    let host = Arc::new(fixture.host);
    crate::settings_dispatch::spawn_settings_dispatch(&store, notifier, Arc::clone(&host));
    let wait = std::time::Duration::from_secs(10);
    store.set("enabled.slow", serde_json::json!(true));
    store.notify("enabled.slow");
    entered.recv_timeout(wait).expect("the start began");

    store.set("control_channel.enabled", serde_json::json!(true));
    store.notify("control_channel.enabled");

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
    fixture.host.slots[0].mark_start_order(1);
    fixture.host.slots[1].mark_start_order(2);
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
        .filter(|slot| slot.is_enabled())
        .map(|slot| slot.gadget.id().to_string())
        .collect();
    assert_eq!(active, ["fixed"]);
}
