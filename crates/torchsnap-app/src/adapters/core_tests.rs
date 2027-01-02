// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Map, Value, json};
use torchsnap_base::settings::WriteTag;

use super::*;

/// A `settings.json` as Torchsnap 0.16 leaves it: the Tauri store plugin's
/// flat object with dotted keys, gadget keys and the update answer.
const PROFILE_0_16: &str = r#"{
  "controlChannel.enabled": false,
  "enabled.calculator": true,
  "enabled.clipboard-manager": false,
  "frecency.enabled": true,
  "gadgets.calculator.historyEnabled": true,
  "gadgets.calculator.retentionDays": 30,
  "gadgets.clipboard-manager.shortcut.open-clipboard": "CmdOrCtrl+Shift+V",
  "globalShortcut": "Alt+Space",
  "mascotMode": "sidekick",
  "randomMascots": false,
  "showNsfwMascots": true,
  "updates.automaticChecks": true,
  "updates.lastCheck": 1763200000,
  "websiteMetadata.cacheTtlDays": 14,
  "welcome.seenRevision": 2
}"#;

/// [`PROFILE_0_16`] under the names the app reads now.
const PROFILE_0_16_MIGRATED: &str = r#"{
  "control_channel.enabled": false,
  "enabled.calculator": true,
  "enabled.clipboard-manager": false,
  "frecency.enabled": true,
  "gadgets.calculator.history_enabled": true,
  "gadgets.calculator.retention_days": 30,
  "gadgets.clipboard-manager.shortcut.open-clipboard": "CmdOrCtrl+Shift+V",
  "global_shortcut": "Alt+Space",
  "mascot_mode": "sidekick",
  "random_mascots": false,
  "show_nsfw_mascots": true,
  "updates.automatic_checks": true,
  "updates.last_check": 1763200000,
  "website_metadata.cache_ttl_days": 14,
  "welcome.seen_revision": 2
}"#;

/// The app saves its settings to the disk, not just to the file system's
/// cache: what the user changed must survive a power loss.
#[test]
fn the_app_opens_its_settings_file_synced() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");

    let store = open_file(path.clone()).expect("opens");
    assert_eq!(store.durability(), Durability::Synced);

    let (store, _) = open_file_or_recover(path).expect("opens");
    assert_eq!(store.durability(), Durability::Synced);
}

fn file_entries(path: &Path) -> Map<String, Value> {
    serde_json::from_slice(&std::fs::read(path).expect("the file exists"))
        .expect("a flat JSON object")
}

#[test]
fn a_new_profile_has_the_control_channel_off_and_a_test_instance_turns_it_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = open_settings(dir.path()).expect("opens");
    assert_eq!(store.get("control_channel.enabled"), Some(json!(false)));

    enable_control_channel(&store);

    assert_eq!(store.get("control_channel.enabled"), Some(json!(true)));
}

/// `tools/bench-view` reads `view.trace` from a test instance, which has
/// nobody to turn the switch on either.
#[test]
fn a_test_instance_turns_the_view_trace_on_and_a_profile_of_a_person_leaves_it_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, _) = open_store_in(&dirs_in(&dir), true).expect("opens");
    assert_eq!(store.get("control_channel.view_trace"), Some(json!(true)));

    let dir = tempfile::tempdir().expect("tempdir");
    let (store, _) = open_store_in(&dirs_in(&dir), false).expect("opens");
    assert_eq!(store.get("control_channel.view_trace"), None);
}

#[test]
fn a_0_16_profile_opens_with_every_value_kept_under_its_new_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("settings.json"), PROFILE_0_16).expect("write");

    let store = open_settings(dir.path()).expect("opens");

    let migrated: Map<String, Value> = serde_json::from_str(PROFILE_0_16_MIGRATED).expect("JSON");
    for (key, value) in &migrated {
        assert_eq!(store.get(key).as_ref(), Some(value), "{key}");
    }
    assert_eq!(store.keys().len(), migrated.len(), "no default was added");
}

/// The first save after an upgrade leaves a file that holds the new names
/// only, every key the user did not touch with its value.
#[test]
fn what_the_settings_port_writes_after_an_upgrade_holds_the_new_names_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, PROFILE_0_16).expect("write");
    let port = CoreSettings::new(open_settings(dir.path()).expect("opens"));

    port.write(
        vec![
            ("mascot_mode".to_owned(), json!("off")),
            ("dev_console.enabled".to_owned(), json!(true)),
            ("updates.last_check".to_owned(), Value::Null),
        ],
        WriteTag::mint(),
    )
    .expect("saves");

    let mut expected: Map<String, Value> =
        serde_json::from_str(PROFILE_0_16_MIGRATED).expect("JSON");
    expected.insert("mascot_mode".into(), json!("off"));
    expected.insert("dev_console.enabled".into(), json!(true));
    expected.remove("updates.last_check");
    assert_eq!(file_entries(&path), expected);
}

/// A file the new build saved opens unchanged.
#[test]
fn a_migrated_profile_opens_as_it_is() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("settings.json"), PROFILE_0_16_MIGRATED).expect("write");

    let store = open_settings(dir.path()).expect("opens");

    let migrated: Map<String, Value> = serde_json::from_str(PROFILE_0_16_MIGRATED).expect("JSON");
    assert_eq!(store.entries().into_iter().collect::<Map<_, _>>(), migrated);
}

#[test]
fn a_new_profile_gets_the_default_settings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app_config_dir = dir.path().join("app.torchsnap");

    let store = open_settings(&app_config_dir).expect("opens");

    assert_eq!(
        store.get("global_shortcut"),
        Some(json!("CmdOrCtrl+Shift+Space"))
    );
    assert_eq!(store.get("updates.automatic_checks"), None);
}

fn dirs_in(dir: &tempfile::TempDir) -> AppDirs {
    AppDirs::resolve_in("app.torchsnap", Some(dir.path())).expect("a profile resolves")
}

#[test]
fn the_settings_file_lies_in_the_app_config_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dirs = dirs_in(&dir);

    open_store_in(&dirs, false).expect("opens");

    assert!(dirs.app_config_dir.join("settings.json").is_file());
    assert!(!dirs.app_data_dir.join("settings.json").exists());
}

#[test]
fn a_damaged_settings_file_starts_on_defaults_and_stays_next_to_the_new_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dirs = dirs_in(&dir);
    std::fs::create_dir_all(&dirs.app_config_dir).expect("mkdir");
    std::fs::write(dirs.app_config_dir.join("settings.json"), "{ broken").expect("write");

    let (store, recovered) = open_store_in(&dirs, false).expect("the start goes on");

    let recovered = recovered.expect("the damage is reported");
    assert_eq!(
        std::fs::read_to_string(&recovered.moved_to).expect("kept"),
        "{ broken"
    );
    assert_eq!(store.get("control_channel.enabled"), Some(json!(false)));
    assert_eq!(
        file_entries(&dirs.app_config_dir.join("settings.json")).get("global_shortcut"),
        Some(&json!("CmdOrCtrl+Shift+Space")),
        "the fresh file holds the defaults"
    );
}

#[test]
fn a_recovered_profile_does_not_get_the_welcome_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dirs = dirs_in(&dir);
    std::fs::create_dir_all(&dirs.app_config_dir).expect("mkdir");
    std::fs::write(dirs.app_config_dir.join("settings.json"), "{ broken").expect("write");

    let (store, _) = open_store_in(&dirs, false).expect("the start goes on");

    assert!(!torchsnap_updates::welcome::welcome_due(
        store.get(WelcomeSeenRevision::KEY).as_ref()
    ));
    assert_eq!(
        file_entries(&dirs.app_config_dir.join("settings.json")).get(WelcomeSeenRevision::KEY),
        Some(&json!(WELCOME_REVISION)),
        "the answer is written, not only held"
    );
}

#[test]
fn a_new_profile_still_gets_the_welcome_and_reports_no_recovery() {
    let dir = tempfile::tempdir().expect("tempdir");

    let (store, recovered) = open_store_in(&dirs_in(&dir), false).expect("opens");

    assert!(recovered.is_none());
    assert!(torchsnap_updates::welcome::welcome_due(
        store.get(WelcomeSeenRevision::KEY).as_ref()
    ));
}

#[test]
fn a_file_that_cannot_be_read_still_stops_the_start() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dirs = dirs_in(&dir);
    // A directory where the file belongs cannot be read as a file.
    std::fs::create_dir_all(dirs.app_config_dir.join("settings.json")).expect("mkdir");

    assert!(open_store_in(&dirs, false).is_err());
}

#[gpui::test]
fn the_open_store_step_hands_the_moved_file_on(cx: &mut gpui::TestAppContext) {
    let moved = PathBuf::from("/data/settings.json.broken-20261117-101500");
    cx.update(|cx| {
        assert_eq!(recovered_settings(cx), None);
        cx.set_global(SettingsRecovery(moved.clone()));
        assert_eq!(recovered_settings(cx), Some(moved));
    });
}

/// The panic hook writes `crash.log` into the log directory, so the
/// console reads it, and writes `crash.seen`, there.
#[gpui::test]
fn the_console_step_gets_the_log_directory_for_the_crash_report(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let dirs = dirs_in(&dir);
    let (store, _) = open_store_in(&dirs, false).expect("opens");

    cx.update(|cx| {
        cx.set_global(OpenedStore(Some(Ok((dirs.clone(), store)))));
        let (crash_dir, _) = opened_parts(cx).expect("the store opened");
        assert_eq!(crash_dir, dirs.log_dir);
    });
}

#[test]
fn a_broken_settings_file_stops_the_start() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("settings.json"), "{ broken").expect("write");
    assert!(open_settings(dir.path()).is_err());
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "waits for a socket the real server binds on core's runtime"
)]
fn the_core_shutdown_removes_the_control_socket() {
    use torchsnap_control::handler::ControlError;
    use torchsnap_control::host::{
        ControlHost, EntryTarget, HostInfo, RunReport, StatusReport, WindowInfo,
    };
    use torchsnap_control::snapshot::LauncherSnapshot;

    /// A host that only says where its socket is.
    struct SocketOnly(PathBuf);

    impl ControlHost for SocketOnly {
        fn socket_path(&self) -> PathBuf {
            self.0.clone()
        }
        fn status(&self) -> Result<StatusReport, ControlError> {
            unreachable!("no client connects")
        }
        fn show(&self) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn hide(&self) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn toggle(&self) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn dismiss(&self) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn set_query(&self, _: &str) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn press_key(&self, _: &str) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn select(&self, _: &EntryTarget) -> Result<(), ControlError> {
            unreachable!("no client connects")
        }
        fn run(&self, _: &EntryTarget, _: &str) -> Result<RunReport, ControlError> {
            unreachable!("no client connects")
        }
        fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
            unreachable!("no client connects")
        }
        fn windows(&self) -> Result<Vec<WindowInfo>, ControlError> {
            unreachable!("no client connects")
        }
        fn info(&self) -> Result<HostInfo, ControlError> {
            unreachable!("no client connects")
        }
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let store = open_settings(dir.path()).expect("opens");
    store.set("control_channel.enabled", json!(true));
    let notifier = Arc::new(SettingsNotifier::new());
    let frecency =
        Arc::new(FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens"));
    let metadata = Arc::new(
        WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
            .expect("starts"),
    );
    let socket = dir.path().join("control.sock");
    let control = control::start_control_server_reactor(
        Arc::new(SocketOnly(socket.clone())),
        &notifier,
        &store,
    );
    runtime::block_on(async {
        for _ in 0..200 {
            if socket.exists() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("the control server did not open its socket");
    });

    let services =
        Arc::new(torchsnap_gadget_services::host_api::host::testing::RecordingHost::default());
    CoreShutdown {
        host: Arc::new(GadgetHost::new(store, frecency, services.clone(), services)),
        metadata,
        control,
    }
    .run();

    assert!(!socket.exists());
}

#[test]
fn the_bundled_gadgets_need_their_folder_in_the_resource_dir() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fake = torchsnap_platform::fake::Fake::new();
    assert_eq!(bundled_gadgets_dir(&fake), None, "no resource dir");
    fake.state().resource_dir = Some(tmp.path().to_owned());
    assert_eq!(bundled_gadgets_dir(&fake), None, "no gadgets inside");
    let gadgets = tmp.path().join("gadgets");
    std::fs::create_dir(&gadgets).expect("create gadgets");
    assert_eq!(bundled_gadgets_dir(&fake), Some(gadgets));
}
