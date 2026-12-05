// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use futures::FutureExt as _;
use futures::executor::block_on;
use serde_json::json;
use torchsnap_core::error::find_source;
use torchsnap_core::settings::{Durability, FileSettingsStore};

use super::*;

fn port_in(dir: &tempfile::TempDir) -> (Arc<dyn SettingsStore>, CoreSettings) {
    port_with(dir, Durability::Synced)
}

fn port_with(
    dir: &tempfile::TempDir,
    durability: Durability,
) -> (Arc<dyn SettingsStore>, CoreSettings) {
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), durability).expect("opens"),
    );
    (store.clone(), CoreSettings::new(store))
}

#[test]
fn a_write_sets_saves_and_announces_each_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, port) = port_in(&dir);
    store.set("updates.skipped_version", json!("0.17.0"));
    let mut changes = port.changes();

    let tag = WriteTag::mint();
    port.write(
        vec![
            ("mascot_mode".to_owned(), json!("off")),
            ("updates.skipped_version".to_owned(), Value::Null),
        ],
        tag,
    )
    .expect("saves");

    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).expect("saved"))
            .expect("JSON");
    assert_eq!(on_disk, json!({"mascot_mode": "off"}));
    assert_eq!(
        block_on(changes.next()),
        Some(Broadcast::Item(SettingChange {
            key: "mascot_mode".to_owned(),
            value: json!("off"),
            writer: Some(tag),
        }))
    );
    assert_eq!(
        block_on(changes.next()),
        Some(Broadcast::Item(SettingChange {
            key: "updates.skipped_version".to_owned(),
            value: Value::Null,
            writer: Some(tag),
        }))
    );
}

/// The update machine saves on the raw store while the port writes the
/// user's changes: set, save and notify, without the port's lock. The
/// race is between the writers, not about the disk, so the saves skip its
/// wait: 800 synced saves are most of what the adapter tests write.
#[test]
fn a_write_racing_a_save_on_the_raw_store_both_succeed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, port) = port_with(&dir, Durability::Unsynced);
    let port = Arc::new(port);

    let writers: Vec<_> = (0..4)
        .map(|thread| {
            let port = port.clone();
            std::thread::spawn(move || {
                for round in 0..100 {
                    let value = json!("x".repeat(1 + (thread + round) % 3 * 2000));
                    port.write(vec![("mascot_mode".to_owned(), value)], WriteTag::mint())
                        .expect("the write saves");
                }
            })
        })
        .collect();
    let updater = {
        let store = store.clone();
        std::thread::spawn(move || {
            for round in 0..400 {
                store.set("updates.last_check", json!(round));
                store.save().expect("the update machine's save succeeds");
                store.notify("updates.last_check");
            }
        })
    };
    for writer in writers {
        writer.join().expect("no write panics");
    }
    updater.join().expect("no save panics");

    let on_disk: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
    )
    .expect("the file is valid JSON");
    assert!(on_disk["mascot_mode"].is_string());
    assert!(on_disk["updates.last_check"].is_number());
}

#[test]
fn an_empty_write_saves_the_store_and_announces_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, port) = port_in(&dir);
    store.set("mascot_mode", json!("off"));
    let mut changes = port.changes();

    port.write(Vec::new(), WriteTag::mint()).expect("saves");

    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).expect("saved"))
            .expect("JSON");
    assert_eq!(on_disk, json!({"mascot_mode": "off"}));
    assert!(
        changes.next().now_or_never().is_none(),
        "no key was written, so none is announced"
    );
}

#[test]
fn an_empty_write_reports_a_failed_save() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (_store, port) = port_in(&dir);
    std::fs::create_dir(dir.path().join("settings.json")).expect("mkdir");

    let error = port
        .write(Vec::new(), WriteTag::mint())
        .expect_err("the save fails");

    assert_eq!(error.message, "Could not save the settings");
}

#[test]
fn a_failed_save_still_announces_and_reports_the_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, port) = port_in(&dir);
    // A directory where the file belongs makes the save fail.
    std::fs::create_dir(dir.path().join("settings.json")).expect("mkdir");
    let mut changes = port.changes();

    let error = port
        .write(
            vec![("frecency.enabled".to_owned(), json!(false))],
            WriteTag::mint(),
        )
        .expect_err("the save fails");

    assert_eq!(error.message, "Could not save the settings");
    let detail = error.detail().expect("the cause is shown");
    assert_eq!(
        error.to_string(),
        format!("Could not save the settings: {detail}")
    );
    assert!(
        error
            .to_string()
            .starts_with("Could not save the settings: save the settings to "),
        "{error}"
    );
    assert!(
        detail.starts_with(&format!(
            "save the settings to {}: move the temporary file into place at ",
            dir.path().join("settings.json").display()
        )),
        "{detail}"
    );
    let cause = error.cause.as_ref().expect("the store error is kept");
    let io = find_source::<std::io::Error>(&***cause).expect("the io error below it is kept");
    assert_eq!(io.kind(), std::io::ErrorKind::IsADirectory);
    assert_eq!(store.get("frecency.enabled"), Some(json!(false)));
    assert!(matches!(block_on(changes.next()), Some(Broadcast::Item(_))));
}
