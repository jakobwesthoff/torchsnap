// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;

fn store_in(dir: &tempfile::TempDir) -> FileSettingsStore {
    FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced).expect("opens")
}

#[test]
fn a_missing_file_is_an_empty_store() {
    let dir = tempfile::tempdir().expect("tempdir");

    let store = store_in(&dir);

    assert!(store.keys().is_empty());
    assert_eq!(store.get("global_shortcut"), None);
}

/// The shape releases up to 0.16 wrote through the Tauri store plugin and the
/// benchmark tools' test profiles use: a flat object with dotted keys.
#[test]
fn reads_a_flat_dotted_key_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{
              "control_channel.enabled": true,
              "gadgets.clipboard-manager.retention_days": 30,
              "global_shortcut": "CmdOrCtrl+Shift+Space"
            }"#,
    )
    .expect("write fixture");

    let store = store_in(&dir);

    assert_eq!(store.get("control_channel.enabled"), Some(json!(true)));
    assert_eq!(
        store.get("gadgets.clipboard-manager.retention_days"),
        Some(json!(30))
    );
    assert_eq!(
        store.get("global_shortcut"),
        Some(json!("CmdOrCtrl+Shift+Space"))
    );
}

#[test]
fn save_writes_a_flat_object_that_opens_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    store.set("frecency.enabled", json!(false));
    store.set("enabled.calculator", json!(true));

    store.save().expect("saves");

    let written: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
    )
    .expect("valid JSON");
    assert_eq!(
        written,
        json!({"frecency.enabled": false, "enabled.calculator": true})
    );
    let reopened = store_in(&dir);
    assert_eq!(reopened.get("frecency.enabled"), Some(json!(false)));
    assert_eq!(directory_names(&dir), ["settings.json"]);
}

#[test]
fn a_failed_save_names_the_file_and_keeps_the_io_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let store = FileSettingsStore::open(&path, Durability::Synced).expect("opens");
    // A directory where the file belongs makes moving the new file
    // into place fail.
    std::fs::create_dir(&path).expect("mkdir");

    let error = store.save().expect_err("the target is a directory");

    let SettingsStoreError::Save { path: failed, .. } = &error;
    assert_eq!(failed, &path);
    assert!(
        crate::error::find_source::<std::io::Error>(&error).is_some(),
        "{}",
        crate::error::Chain(&error)
    );
    let text = crate::error::Chain(&error).to_string();
    assert!(
        text.starts_with(&format!(
            "save the settings to {}: move the temporary file into place at {}: ",
            path.display(),
            path.display()
        )),
        "{text}"
    );
    // The failed save leaves no temporary file behind.
    assert_eq!(directory_names(&dir), ["settings.json"]);
}

/// Core's blocking pool, the update machine and the settings drain all
/// save through one store. Every save must succeed and the file must
/// always be one writer's complete output. The atomic replacement is the
/// same with and without the wait for the disk, so the many-save run
/// skips the wait and the `Synced` run keeps a few saves. The two values
/// only have to differ in length, so that a mix of two saves would not
/// parse, and every save writes one of them.
fn concurrent_saves_leave_a_parsable_file(durability: Durability, threads: usize, rounds: usize) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = std::sync::Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), durability).expect("opens"),
    );
    let long = "x".repeat(256);

    let writers: Vec<_> = (0..threads)
        .map(|thread| {
            let store = store.clone();
            let long = long.clone();
            std::thread::spawn(move || {
                for round in 0..rounds {
                    let value = if (thread + round) % 2 == 0 {
                        json!(long)
                    } else {
                        json!("short")
                    };
                    store.set("k", value);
                    store.save().expect("every concurrent save succeeds");
                }
            })
        })
        .collect();
    for handle in writers {
        handle.join().expect("no save panics");
    }

    let written: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
    )
    .expect("the file is valid JSON");
    assert!(written["k"] == json!(long) || written["k"] == json!("short"));
    assert_eq!(directory_names(&dir), ["settings.json"]);
}

#[test]
fn concurrent_saves_all_succeed_and_leave_a_parsable_file() {
    concurrent_saves_leave_a_parsable_file(Durability::Unsynced, 8, 200);
}

#[test]
fn a_few_concurrent_synced_saves_succeed_and_leave_a_parsable_file() {
    concurrent_saves_leave_a_parsable_file(Durability::Synced, 4, 5);
}

#[test]
fn a_store_reports_the_durability_it_was_opened_with() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");

    for durability in [Durability::Synced, Durability::Unsynced] {
        let store = FileSettingsStore::open(&path, durability).expect("opens");
        assert_eq!(store.durability(), durability);
    }
}

#[test]
fn a_recovering_open_keeps_the_durability_it_was_given() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");

    for durability in [Durability::Synced, Durability::Unsynced] {
        let (store, recovered) =
            FileSettingsStore::open_or_recover(&path, durability).expect("recovers");
        assert!(recovered.is_none(), "a missing file is not damaged");
        assert_eq!(store.durability(), durability);
    }

    std::fs::write(&path, "{ broken").expect("write fixture");
    let (store, recovered) =
        FileSettingsStore::open_or_recover(&path, Durability::Unsynced).expect("recovers");
    assert!(recovered.is_some(), "the broken file is moved aside");
    assert_eq!(store.durability(), Durability::Unsynced);
}

/// An unsynced save replaces the file as a synced one does: the content
/// opens again and no temporary file stays.
#[test]
fn an_unsynced_save_writes_a_file_that_opens_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let store = FileSettingsStore::open(&path, Durability::Unsynced).expect("opens");
    store.set("frecency.enabled", json!(false));

    store.save().expect("saves");

    let reopened = FileSettingsStore::open(&path, Durability::Unsynced).expect("reopens");
    assert_eq!(reopened.get("frecency.enabled"), Some(json!(false)));
    assert_eq!(directory_names(&dir), ["settings.json"]);
}

fn directory_names(dir: &tempfile::TempDir) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .expect("reads the directory")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// The file can hold tokens, so only its owner may read it.
#[cfg(unix)]
#[test]
fn save_leaves_the_settings_file_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let mode = |path: &std::path::Path| {
        std::fs::metadata(path)
            .expect("file exists")
            .permissions()
            .mode()
            & 0o777
    };
    let store = store_in(&dir);

    store.save().expect("saves");
    assert_eq!(mode(&path), 0o600);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    store.save().expect("saves again");
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn save_creates_a_missing_parent_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("app.torchsnap").join("settings.json");
    let store = FileSettingsStore::open(&path, Durability::Synced).expect("opens");

    store.save().expect("saves");

    assert!(path.exists());
}

#[test]
fn a_file_that_is_not_a_flat_object_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    for content in ["", "[1, 2]", "not json", "\"text\""] {
        std::fs::write(&path, content).expect("write fixture");

        assert!(
            FileSettingsStore::open(&path, Durability::Synced).is_err(),
            "{content:?}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(&path).expect("file kept"),
        "\"text\""
    );
}

fn recover(dir: &tempfile::TempDir) -> (FileSettingsStore, Option<Recovered>) {
    FileSettingsStore::open_or_recover(dir.path().join("settings.json"), Durability::Synced)
        .expect("recovers")
}

#[test]
fn an_unparsable_file_is_moved_aside_and_the_store_starts_empty() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{ "a": 1,"#).expect("write fixture");

    let (store, recovered) = recover(&dir);

    let recovered = recovered.expect("the damage is reported");
    assert!(store.keys().is_empty());
    assert!(!path.exists(), "the damaged file is not left in place");
    let name = recovered
        .moved_to
        .file_name()
        .expect("a file name")
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("settings.json.broken-"), "{name}");
    assert_eq!(recovered.moved_to.parent(), Some(dir.path()));
    assert_eq!(
        std::fs::read_to_string(&recovered.moved_to).expect("kept"),
        r#"{ "a": 1,"#
    );
    assert!(recovered.error.contains("parse"), "{}", recovered.error);
    // The next save writes a fresh file next to the kept one.
    store.set("b", json!(2));
    store.save().expect("saves");
    assert_eq!(store_in(&dir).get("b"), Some(json!(2)));
}

#[test]
fn two_recoveries_in_one_second_keep_both_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let now = civil::date(2026, 1, 2).at(3, 4, 5, 0);

    std::fs::write(&path, "first {").expect("write");
    let first = recover_at(&path, Durability::Synced, now)
        .expect("recovers")
        .1
        .expect("moved");
    std::fs::write(&path, "second {").expect("write");
    let second = recover_at(&path, Durability::Synced, now)
        .expect("recovers")
        .1
        .expect("moved");

    assert_ne!(first.moved_to, second.moved_to);
    assert_eq!(
        std::fs::read_to_string(&first.moved_to).expect("kept"),
        "first {"
    );
    assert_eq!(
        std::fs::read_to_string(&second.moved_to).expect("kept"),
        "second {"
    );
    assert!(
        second
            .moved_to
            .to_string_lossy()
            .ends_with("20260102-030405-1"),
        "{}",
        second.moved_to.display()
    );
}

#[test]
fn a_damaged_file_is_named_after_the_local_time_to_the_second() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, "{").expect("write");
    let now = civil::date(2026, 1, 2).at(3, 4, 5, 999_999_999);

    let recovered = recover_at(&path, Durability::Synced, now)
        .expect("recovers")
        .1
        .expect("moved");

    assert_eq!(
        recovered.moved_to,
        dir.path().join("settings.json.broken-20260102-030405")
    );
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_and_stays_where_it_is() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    // A directory where the file belongs cannot be read as a file.
    std::fs::create_dir(&path).expect("mkdir");

    assert!(FileSettingsStore::open_or_recover(&path, Durability::Synced).is_err());

    assert!(path.is_dir());
    assert_eq!(directory_names(&dir), ["settings.json"]);
}

#[test]
fn a_valid_or_missing_file_is_not_a_recovery() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(recover(&dir).1.is_none());

    std::fs::write(dir.path().join("settings.json"), r#"{"a": 1}"#).expect("write");
    let (store, recovered) = recover(&dir);

    assert!(recovered.is_none());
    assert_eq!(store.get("a"), Some(json!(1)));
    assert_eq!(directory_names(&dir), ["settings.json"]);
}

#[test]
fn delete_reports_whether_the_key_existed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    store.set("mascot_mode", json!("center"));

    assert!(store.delete("mascot_mode"));
    assert!(!store.delete("mascot_mode"));
    assert_eq!(store.get("mascot_mode"), None);
}

#[test]
fn entries_and_keys_list_what_is_set() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    store.set("b", json!(2));
    store.set("a", json!(1));

    assert_eq!(store.keys(), vec!["a", "b"]);
    assert_eq!(
        store.entries(),
        vec![("a".to_string(), json!(1)), ("b".to_string(), json!(2))]
    );
}

#[test]
fn set_stays_quiet_and_notify_announces_the_current_value() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    let mut changes = store.subscribe();

    store.set("random_mascots", json!(false));
    assert!(changes.try_recv().is_err());

    store.notify("random_mascots");
    assert_eq!(
        changes.try_recv().expect("announced"),
        SettingChange {
            key: "random_mascots".to_string(),
            value: json!(false),
            writer: None,
        }
    );
}

#[test]
fn notify_as_announces_the_current_value_tagged_with_its_writer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    let mut changes = store.subscribe();
    let writer = WriteTag::mint();

    store.set("random_mascots", json!(false));
    store.notify_as("random_mascots", writer);

    assert_eq!(
        changes.try_recv().expect("announced"),
        SettingChange {
            key: "random_mascots".to_string(),
            value: json!(false),
            writer: Some(writer),
        }
    );
}

#[test]
fn notify_announces_without_a_writer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    let mut changes = store.subscribe();

    store.notify("random_mascots");

    assert_eq!(changes.try_recv().expect("announced").writer, None);
}

#[test]
fn a_tagged_announcement_carries_the_value_another_writer_stored_since() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    let mut changes = store.subscribe();
    let writer = WriteTag::mint();

    store.set("random_mascots", json!(false));
    store.set("random_mascots", json!(true));
    store.notify_as("random_mascots", writer);

    let announced = changes.try_recv().expect("announced");
    assert_eq!(announced.value, json!(true));
    assert_eq!(announced.writer, Some(writer));
}

#[test]
fn every_minted_tag_differs_from_every_other() {
    let tags: std::collections::HashSet<WriteTag> = (0..1000).map(|_| WriteTag::mint()).collect();
    assert_eq!(tags.len(), 1000);
}

/// Several writers set and announce one key at once. Each announcement must
/// carry the value the store held at its place in the channel, so the last
/// announcement is the store's final value. An announcement that read its
/// value before another writer's set and sent after that writer's
/// announcement would end the channel on a value the store no longer
/// holds.
#[test]
fn the_last_announcement_of_a_key_carries_the_value_the_store_ends_on() {
    const ROUNDS: usize = 20_000;
    const WRITERS: usize = 4;
    let dir = tempfile::tempdir().expect("tempdir");
    let store = std::sync::Arc::new(store_in(&dir));
    let mut changes = store.subscribe();
    let mut stale_endings = 0;

    // The same writers run every round, started together by `start`, so
    // their sets and announcements overlap as often as the scheduler
    // allows. `end` holds the test until all of them have announced. Both
    // count the test's own thread, which drives the rounds. A thread per
    // writer and round would spend nearly the whole test starting threads.
    let start = std::sync::Arc::new(std::sync::Barrier::new(WRITERS + 1));
    let end = std::sync::Arc::new(std::sync::Barrier::new(WRITERS + 1));
    let writers: Vec<_> = (0..WRITERS)
        .map(|writer| {
            let store = store.clone();
            let (start, end) = (start.clone(), end.clone());
            std::thread::spawn(move || {
                for attempt in 0..ROUNDS {
                    start.wait();
                    store.set("k", json!(format!("{writer}-{attempt}")));
                    store.announce("k", None);
                    end.wait();
                }
            })
        })
        .collect();

    for _ in 0..ROUNDS {
        start.wait();
        end.wait();
        let mut last = None;
        loop {
            match changes.try_recv() {
                Ok(change) => last = Some(change),
                Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        let last = last.expect("the writers announced");
        if Some(last.value) != store.get("k") {
            stale_endings += 1;
        }
    }
    for writer in writers {
        writer.join().expect("the writer finishes");
    }

    assert_eq!(
        stale_endings, 0,
        "{stale_endings} of {ROUNDS} rounds ended on a stale announcement"
    );
}

#[test]
fn notify_of_an_unset_key_announces_null() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    let mut changes = store.subscribe();

    store.notify("gone");

    assert_eq!(changes.try_recv().expect("announced").value, Value::Null);
}

#[test]
fn notify_without_subscribers_does_not_fail() {
    let dir = tempfile::tempdir().expect("tempdir");

    store_in(&dir).notify("anything");
}

#[test]
fn reload_announces_changed_added_and_removed_keys() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"kept": 1, "changed": 1, "removed": 1}"#).expect("write");
    let store = store_in(&dir);
    let mut changes = store.subscribe();
    std::fs::write(&path, r#"{"kept": 1, "changed": 2, "added": 1}"#).expect("write");

    let mut reloaded = store.reload().expect("reloads");
    reloaded.sort();

    assert_eq!(reloaded, vec!["added", "changed", "removed"]);
    assert_eq!(store.get("changed"), Some(json!(2)));
    assert_eq!(store.get("removed"), None);
    let mut announced = Vec::new();
    while let Ok(change) = changes.try_recv() {
        announced.push((change.key, change.value));
    }
    announced.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        announced,
        vec![
            ("added".to_string(), json!(1)),
            ("changed".to_string(), json!(2)),
            ("removed".to_string(), Value::Null),
        ]
    );
}

#[test]
fn reload_of_an_unchanged_file_announces_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    store.set("a", json!(1));
    store.save().expect("saves");

    assert!(store.reload().expect("reloads").is_empty());
}

#[test]
fn a_broken_file_keeps_the_entries_on_reload() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    store.set("a", json!(1));
    std::fs::write(dir.path().join("settings.json"), "{ broken").expect("write");

    assert!(store.reload().is_err());
    assert_eq!(store.get("a"), Some(json!(1)));
}

// =========================================================
// Files written by 0.16
// =========================================================

const FILE_OF_0_16: &str = r#"{
  "globalShortcut": "Alt+Space",
  "mascotMode": "sidekick",
  "gadgets.calculator.retentionDays": 30,
  "enabled.calculator": true
}"#;

fn write_file_of_0_16(dir: &tempfile::TempDir) {
    std::fs::write(dir.path().join("settings.json"), FILE_OF_0_16).expect("write fixture");
}

#[test]
fn a_file_of_0_16_is_served_under_the_new_names_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file_of_0_16(&dir);

    let store = store_in(&dir);

    assert_eq!(store.get("global_shortcut"), Some(json!("Alt+Space")));
    assert_eq!(store.get("mascot_mode"), Some(json!("sidekick")));
    assert_eq!(
        store.get("gadgets.calculator.retention_days"),
        Some(json!(30))
    );
    assert_eq!(store.get("enabled.calculator"), Some(json!(true)));
    assert_eq!(store.get("globalShortcut"), None);
    assert_eq!(store.get("gadgets.calculator.retentionDays"), None);
}

#[test]
fn the_next_save_writes_the_migrated_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file_of_0_16(&dir);
    let store = store_in(&dir);

    store.save().expect("saves");

    let written: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join("settings.json")).expect("file exists"),
    )
    .expect("valid JSON");
    assert_eq!(
        written,
        json!({
            "global_shortcut": "Alt+Space",
            "mascot_mode": "sidekick",
            "gadgets.calculator.retention_days": 30,
            "enabled.calculator": true,
        })
    );
}

#[test]
fn the_record_of_a_migrated_file_is_in_the_settings_migration_thread() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file_of_0_16(&dir);

    let records = torchsnap_test_support::log_capture::capture(|| {
        store_in(&dir);
    });

    let migrated: Vec<_> = records
        .iter()
        .filter(|record| record.message.starts_with("migrated the settings"))
        .collect();
    assert_eq!(migrated.len(), 1, "{records:?}");
    assert_eq!(migrated[0].threads, ["migration:settings"]);
}

#[test]
fn a_migrated_file_reads_the_same_on_every_open() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file_of_0_16(&dir);
    store_in(&dir).save().expect("saves");

    let again = store_in(&dir);

    assert_eq!(again.get("mascot_mode"), Some(json!("sidekick")));
    assert_eq!(again.keys().len(), 4);
}

#[test]
fn the_recovering_open_migrates_too() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file_of_0_16(&dir);

    let (store, recovered) = recover(&dir);

    assert!(recovered.is_none());
    assert_eq!(store.get("mascot_mode"), Some(json!("sidekick")));
    assert_eq!(store.get("mascotMode"), None);
}

#[test]
fn a_reload_migrates_a_file_edited_with_old_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(&dir);
    write_file_of_0_16(&dir);

    let mut changed = store.reload().expect("reloads");
    changed.sort();

    assert_eq!(
        changed,
        [
            "enabled.calculator",
            "gadgets.calculator.retention_days",
            "global_shortcut",
            "mascot_mode",
        ]
    );
    assert_eq!(store.get("mascot_mode"), Some(json!("sidekick")));
}
