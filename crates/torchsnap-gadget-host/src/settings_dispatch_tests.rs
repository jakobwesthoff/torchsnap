// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::lifecycle::{GadgetSlot, SlotChange};
use crate::settings_dispatch::{deliver_setting_change, route_setting_key};
use crate::test_support::recording_gadget::{RecordingGadget, fixture, setting};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use torchsnap_gadget_manifest::test_support::gid;

use std::sync::Mutex;

use serde_json::json;
use tokio::sync::broadcast;

use super::*;
use torchsnap_base::settings::keys::ControlChannelEnabled;
use torchsnap_base::settings::{Durability, FileSettingsStore};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;

fn change(key: &str, value: Value) -> SettingChange {
    SettingChange {
        key: key.to_string(),
        value,
        writer: None,
    }
}

fn empty_store() -> (tempfile::TempDir, FileSettingsStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
        .expect("opens");
    (dir, store)
}

#[test]
fn a_panic_in_one_reaction_does_not_stop_the_later_ones() {
    let (_dir, store) = empty_store();
    let (tx, rx) = broadcast::channel(16);
    tx.send(change("gadgets.broken.mode", json!("a"))).unwrap();
    tx.send(change("gadgets.fine.mode", json!("b"))).unwrap();
    drop(tx);
    let seen = Mutex::new(Vec::new());

    run_dispatch(rx, &store, |key, value| {
        assert!(!key.contains("broken"), "gadget bug");
        seen.lock().unwrap().push((key.to_string(), value));
    });

    assert_eq!(
        *seen.lock().unwrap(),
        vec![("gadgets.fine.mode".to_string(), json!("b"))]
    );
}

#[test]
fn falling_behind_the_channel_applies_the_current_value_of_every_key() {
    let (_dir, store) = empty_store();
    store.set("alpha", json!(1));
    store.set("beta", json!(2));
    let (tx, rx) = broadcast::channel(2);
    // Five announcements into room for two: the first three are lost.
    for n in 0..5 {
        tx.send(change("gamma", json!(n))).unwrap();
    }
    drop(tx);
    let seen = Mutex::new(Vec::new());

    run_dispatch(rx, &store, |key, value| {
        seen.lock().unwrap().push((key.to_string(), value));
    });

    let seen = seen.into_inner().unwrap();
    assert!(seen.contains(&("alpha".to_string(), json!(1))), "{seen:?}");
    assert!(seen.contains(&("beta".to_string(), json!(2))), "{seen:?}");
}

#[test]
fn a_panic_during_the_resync_does_not_skip_the_other_keys() {
    let (_dir, store) = empty_store();
    store.set("alpha", json!(1));
    store.set("beta", json!(2));
    let (tx, rx) = broadcast::channel(1);
    tx.send(change("x", json!(0))).unwrap();
    tx.send(change("x", json!(1))).unwrap();
    drop(tx);
    let seen = Mutex::new(Vec::new());

    run_dispatch(rx, &store, |key, _| {
        assert_ne!(key, "alpha", "gadget bug");
        seen.lock().unwrap().push(key.to_string());
    });

    assert!(seen.lock().unwrap().contains(&"beta".to_string()));
}

fn panic_record(key: &str) -> torchsnap_test_support::log_capture::Captured {
    let records = torchsnap_test_support::log_capture::capture(|| {
        guarded("the gadget host", key, || panic!("gadget bug"));
    });
    let [record] = <[_; 1]>::try_from(records).expect("one record expected");
    record
}

#[test]
fn a_panic_on_a_gadget_setting_is_logged_at_that_gadget() {
    let record = panic_record("gadgets.clipboard.polling_interval");

    assert_eq!(record.level, log::Level::Error);
    assert_eq!(
        record.message,
        "Could not handle the change of `gadgets.clipboard.polling_interval`, \
         as the gadget host panicked: gadget bug"
    );
    assert_eq!(record.gadget.as_deref(), Some("clipboard"));
}

#[test]
fn a_panic_on_an_enabled_switch_is_logged_at_that_gadget() {
    assert_eq!(
        panic_record("enabled.clipboard").gadget.as_deref(),
        Some("clipboard")
    );
}

#[test]
fn a_panic_on_a_key_outside_the_gadget_namespaces_is_a_host_record() {
    assert_eq!(panic_record("control_channel.enabled").gadget, None);
}

#[test]
fn falling_behind_is_a_host_record() {
    let (_dir, store) = empty_store();
    let (tx, rx) = broadcast::channel(1);
    tx.send(change("x", json!(0))).unwrap();
    tx.send(change("x", json!(1))).unwrap();
    drop(tx);

    let records = torchsnap_test_support::log_capture::capture(|| {
        run_dispatch(rx, &store, |_, _| {});
    });

    let behind: Vec<_> = records
        .iter()
        .filter(|record| record.message.contains("after missing"))
        .collect();
    assert_eq!(behind.len(), 1, "{records:?}");
    assert_eq!(behind[0].gadget, None);
}

#[test]
fn guarded_work_runs_inside_a_recovery_scope() {
    let seen = std::cell::Cell::new(None);
    guarded("a test", "key", || {
        seen.set(Some(torchsnap_base::panics::is_recovering()));
    });
    assert_eq!(seen.get(), Some(true));
    assert!(!torchsnap_base::panics::is_recovering());
}

#[test]
fn an_announced_change_reaches_the_notifier_watchers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens"),
    );
    let notifier = Arc::new(SettingsNotifier::new());
    let frecency = Arc::new(
        FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens frecency"),
    );
    let services =
        Arc::new(torchsnap_gadget_services::host_api::host::testing::RecordingHost::default());
    let host = Arc::new(GadgetHost::new(
        Arc::clone(&store),
        frecency,
        services.clone(),
        services,
    ));
    let mut watch = notifier.watch_with_initial::<ControlChannelEnabled>(json!(false));
    spawn_settings_dispatch(&store, Arc::clone(&notifier), host);

    store.set("control_channel.enabled", json!(true));
    store.notify("control_channel.enabled");

    let changed = torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(5), watch.changed()).await
    });
    assert_eq!(changed.expect("the change arrived in time"), Some(true));
}

#[test]
fn an_enabled_key_routes_to_the_gadgets_switch() {
    assert_eq!(
        route_setting_key("enabled.clipboard"),
        Some((gid("clipboard"), SlotChange::Enabled))
    );
}

#[test]
fn a_gadget_key_routes_to_its_relative_setting() {
    assert_eq!(
        route_setting_key("gadgets.clipboard.retention_days"),
        Some((gid("clipboard"), setting("retention_days")))
    );
}

#[test]
fn a_gadget_key_splits_at_the_first_dot_after_the_gadget_id() {
    assert_eq!(
        route_setting_key("gadgets.clipboard.history.limit"),
        Some((gid("clipboard"), setting("history.limit")))
    );
}

#[test]
fn a_gadget_key_without_a_setting_routes_nowhere() {
    assert_eq!(route_setting_key("gadgets.clipboard"), None);
}

#[test]
fn a_key_outside_the_gadget_namespaces_routes_nowhere() {
    assert_eq!(route_setting_key("global_shortcut"), None);
}

#[test]
fn a_key_whose_gadget_id_breaks_the_id_rule_routes_nowhere() {
    for key in [
        "enabled.",
        "enabled.Not An Id",
        "enabled.-edge-",
        "gadgets..volume",
        "gadgets.Not An Id.volume",
        "gadgets.../etc.volume",
    ] {
        assert_eq!(route_setting_key(key), None, "{key}");
    }
}

// ---------------------------------------------------
// deliver_setting_change
// ---------------------------------------------------

/// Two running slots, for gadgets `first` and `second`.
fn two_slots() -> (Vec<GadgetSlot>, Arc<RecordingGadget>, Arc<RecordingGadget>) {
    let first = fixture(
        RecordingGadget {
            id: gid("first"),
            ..RecordingGadget::default()
        },
        true,
    )
    .already_running();
    let second = fixture(
        RecordingGadget {
            id: gid("second"),
            ..RecordingGadget::default()
        },
        true,
    )
    .already_running();
    let (first_gadget, second_gadget) = (Arc::clone(&first.gadget), Arc::clone(&second.gadget));
    let slots = [first.slot, second.slot]
        .into_iter()
        .map(|slot| Arc::into_inner(slot).expect("the fixture holds the only reference"))
        .collect();
    (slots, first_gadget, second_gadget)
}

#[test]
fn a_change_goes_to_the_slot_of_its_gadget() {
    let (slots, first, second) = two_slots();

    deliver_setting_change(&slots, "gadgets.second.theme", json!("dark"));
    deliver_setting_change(&slots, "enabled.first", json!(false));

    assert_eq!(first.disables.load(Ordering::SeqCst), 1);
    assert!(
        first
            .setting_changes
            .lock()
            .expect("not poisoned")
            .is_empty()
    );
    assert_eq!(second.disables.load(Ordering::SeqCst), 0);
    assert_eq!(
        *second.setting_changes.lock().expect("not poisoned"),
        [("theme".to_string(), json!("dark"))]
    );
}

#[test]
fn a_change_for_a_gadget_id_that_breaks_the_id_rule_is_ignored() {
    let (slots, first, second) = two_slots();

    deliver_setting_change(&slots, "enabled.First", json!(false));
    deliver_setting_change(&slots, "gadgets.Not An Id.theme", json!("dark"));
    deliver_setting_change(&slots, "gadgets..theme", json!("dark"));

    for gadget in [first, second] {
        assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
        assert!(
            gadget
                .setting_changes
                .lock()
                .expect("not poisoned")
                .is_empty()
        );
    }
    assert!(slots.iter().all(GadgetSlot::is_enabled));
}

#[test]
fn a_change_for_no_registered_gadget_is_ignored() {
    let (slots, first, second) = two_slots();

    deliver_setting_change(&slots, "gadgets.ghost.theme", json!("dark"));
    deliver_setting_change(&slots, "enabled.ghost", json!(false));
    deliver_setting_change(&slots, "global_shortcut", json!("Cmd+Space"));

    for gadget in [first, second] {
        assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
        assert!(
            gadget
                .setting_changes
                .lock()
                .expect("not poisoned")
                .is_empty()
        );
    }
    assert!(slots.iter().all(GadgetSlot::is_enabled));
}

#[test]
fn a_gadget_that_does_not_run_gets_no_setting_change_then_or_later() {
    let off = fixture(RecordingGadget::default(), false);
    let slots = std::slice::from_ref(&*off.slot);

    deliver_setting_change(slots, "gadgets.recorder.theme", json!("dark"));
    assert!(off.setting_changes().is_empty());

    deliver_setting_change(slots, "enabled.recorder", json!(true));
    assert_eq!(off.enables(), 1);
    assert!(off.setting_changes().is_empty());
}

#[test]
fn a_gadget_that_is_switched_on_but_does_not_run_gets_no_setting_change() {
    let stopped = fixture(RecordingGadget::default(), true);
    let slots = std::slice::from_ref(&*stopped.slot);

    deliver_setting_change(slots, "gadgets.recorder.theme", json!("dark"));

    assert!(stopped.setting_changes().is_empty());
}
