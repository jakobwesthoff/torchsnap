// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use std::sync::Mutex;

use serde_json::json;
use tokio::sync::broadcast;

use super::*;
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
    let mut watch = notifier.watch_with_initial::<bool>("control_channel.enabled", json!(false));
    spawn_settings_dispatch(&store, Arc::clone(&notifier), host);

    store.set("control_channel.enabled", json!(true));
    store.notify("control_channel.enabled");

    let changed = torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(5), watch.changed()).await
    });
    assert_eq!(changed.expect("the change arrived in time"), Some(true));
}
