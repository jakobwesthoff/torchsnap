// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The capabilities built from the services.

use crate::ProvisioningContext;
use crate::test_support::host_fixture::*;
use std::sync::Arc;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::permissions::{FsPermissionsDef, OpenerPermissionsDef};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::CapRequest;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, ClipboardChange, ContentOrigin, WriteMarks,
};
use torchsnap_gadget_services::host_api::gadget_status::HostNotes;
use torchsnap_gadget_services::host_api::gadget_status::{HostNoteKind, notes_of};
use torchsnap_gadget_services::host_api::host::testing::{PickBehaviour, dirs_below};

/// The host's notes about `id`, for a capability nobody watches.
fn unheard_notes(id: GadgetId) -> HostNotes {
    HostNotes::new(&id, Arc::default(), Collector::new(false).log())
}

// =========================================================
// Capabilities built from the services
// =========================================================

#[test]
fn the_clipboard_cap_writes_through_the_services() {
    let fixture = fixture();
    let copied = vec![ClipContent::Text("copied".to_owned())];
    let concealed = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };

    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("notes"),
            &[CapRequest::Clipboard],
            &fixture.context(),
            None,
            &unheard_notes(gid("notes")),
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
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("notes"),
            &[CapRequest::Clipboard],
            &fixture.context(),
            None,
            &unheard_notes(gid("notes")),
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
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("importer"),
            &[CapRequest::Filesystem {
                permissions: FsPermissionsDef {
                    read: Vec::new(),
                    pick: true,
                },
            }],
            &fixture.context(),
            None,
            &unheard_notes(gid("importer")),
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
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("reader"),
            &[CapRequest::Filesystem {
                permissions: FsPermissionsDef {
                    read: vec!["${home}/*.txt".to_owned()],
                    pick: false,
                },
            }],
            &fixture.context(),
            None,
            &unheard_notes(gid("reader")),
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

#[tokio::test(flavor = "multi_thread")]
async fn the_filesystem_cap_keeps_out_of_torchsnaps_own_directories() {
    let fixture = fixture();
    let context = fixture.context();
    let data = context.dirs.app_data_dir.clone();
    let database = data.join("gadget-home/other/sql/storage.sqlite3");
    std::fs::create_dir_all(database.parent().expect("a parent")).expect("create the folder");
    std::fs::write(&database, b"contents").expect("write the database");
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("reader"),
            &[CapRequest::Filesystem {
                permissions: FsPermissionsDef {
                    read: vec![format!("{}/**", data.display())],
                    pick: false,
                },
            }],
            &context,
            None,
            &unheard_notes(gid("reader")),
        )
        .expect("caps");

    let refused = caps
        .filesystem
        .as_ref()
        .expect("filesystem cap")
        .read_file(database.to_str().expect("UTF-8"), false);

    assert!(
        matches!(
            refused,
            Err(torchsnap_gadget_services::caps::FilesystemCapError::Denied(
                _
            ))
        ),
        "{refused:?}"
    );
}

#[test]
fn the_app_commands_cap_runs_the_granted_commands_through_the_services() {
    let fixture = fixture();
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("remote"),
            &[CapRequest::AppCommands {
                permissions: [torchsnap_gadget_manifest::permissions::AppCommand::Quit].into(),
            }],
            &fixture.context(),
            None,
            &unheard_notes(gid("remote")),
        )
        .expect("caps");
    let commands = caps.app_commands.as_ref().expect("app commands cap");

    commands.quit().expect("granted");
    commands.open_settings().expect_err("not granted");

    assert_eq!(fixture.services.calls(), ["quit"]);
}

#[test]
fn the_system_actions_cap_starts_the_granted_actions_through_the_services() {
    use torchsnap_gadget_manifest::permissions::SystemAction;

    let fixture = fixture();
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("remote"),
            &[CapRequest::SystemActions {
                permissions: [SystemAction::Sleep].into(),
            }],
            &fixture.context(),
            None,
            &unheard_notes(gid("remote")),
        )
        .expect("caps");
    let actions = caps.system_actions.as_ref().expect("system actions cap");

    drop(actions.start(SystemAction::Sleep).expect("granted"));
    actions
        .start(SystemAction::Restart)
        .expect_err("not granted");

    assert_eq!(fixture.services.calls(), ["start_system_action sleep"]);
}

#[test]
fn the_opener_cap_opens_through_the_services_within_its_permissions() {
    let fixture = fixture();
    let caps = fixture
        .host
        .build_provisioned_caps(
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
            &unheard_notes(gid("links")),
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
    let caps = fixture
        .host
        .build_provisioned_caps(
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
            &unheard_notes(gid("links")),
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

    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("notes"),
            &[CapRequest::SqlStorage {
                config: torchsnap_gadget_services::caps::SqlStorageConfig {
                    migrations: vec!["CREATE TABLE notes (id INTEGER PRIMARY KEY);".to_string()],
                    max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                },
            }],
            &fixture.context(),
            None,
            &unheard_notes(gid("notes")),
        )
        .expect("caps");

    let database = dirs_below(fixture.dir.path())
        .app_data_dir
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

/// The database lies in the gadget's own directory, so an id that begins
/// with another one gets a directory beside it, not inside it.
#[test]
fn two_gadgets_get_separate_database_directories() {
    let fixture = fixture();
    let database_of = |id: &str| {
        fixture
            .host
            .build_provisioned_caps(
                &gid(id),
                &[CapRequest::SqlStorage {
                    config: torchsnap_gadget_services::caps::SqlStorageConfig {
                        migrations: Vec::new(),
                        max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                    },
                }],
                &fixture.context(),
                None,
                &unheard_notes(gid(id)),
            )
            .expect("caps")
            .sql_storage
            .as_ref()
            .expect("sql cap")
            .db_path()
            .to_path_buf()
    };

    let homes = dirs_below(fixture.dir.path())
        .app_data_dir
        .join("gadget-home");
    assert_eq!(database_of("foo"), homes.join("foo/sql/storage.sqlite3"));
    assert_eq!(
        database_of("foo-bar"),
        homes.join("foo-bar/sql/storage.sqlite3")
    );
}

/// A turn-off or a quit cuts the migrations, so a long limit holds
/// nothing the user cannot stop, and a migration that rebuilds a large
/// database gets its time.
#[test]
fn the_migrations_of_a_gadget_get_five_minutes() {
    assert_eq!(
        super::super::MIGRATION_TIMEOUT,
        std::time::Duration::from_secs(300)
    );
}

#[test]
fn a_migration_that_never_ends_fails_the_open_with_the_time_limit_set_at_provisioning() {
    // On a thread of its own, so a migration that nothing stops fails
    // the test after ten seconds instead of hanging it.
    let (sender, receiver) = std::sync::mpsc::channel();
    let opening = std::thread::spawn(move || {
        let fixture = fixture();
        let context = ProvisioningContext {
            migration_limit: std::time::Duration::from_millis(200),
            ..fixture.context()
        };
        let caps = fixture
            .host
            .build_provisioned_caps(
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
                &unheard_notes(gid("notes")),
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
    // The thread drops the fixture, which removes its directory, only
    // after it has sent the result.
    opening.join().expect("the opening thread does not panic");

    let error = result.expect_err("the migration never finishes");
    assert!(error.contains("ran past the call's time limit"), "{error}");
}

#[test]
fn the_settings_cap_reads_the_store_under_the_gadgets_namespace() {
    let fixture = fixture();
    fixture
        .store
        .set("gadgets.notes.fontSize", serde_json::json!(14));

    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("notes"),
            &[CapRequest::Settings],
            &fixture.context(),
            None,
            &unheard_notes(gid("notes")),
        )
        .expect("caps");

    assert_eq!(
        caps.settings
            .as_ref()
            .expect("settings cap")
            .get_raw("fontSize"),
        Some("14".to_owned())
    );
}

#[test]
fn the_clipboard_watch_cap_hears_of_copies_through_the_services() {
    let fixture = fixture();
    let caps = fixture
        .host
        .build_provisioned_caps(
            &gid("notes"),
            &[CapRequest::ClipboardWatch],
            &fixture.context(),
            None,
            &unheard_notes(gid("notes")),
        )
        .expect("caps");
    let cap = caps.clipboard_watch.as_ref().expect("clipboard watch cap");
    let (told, numbers) = std::sync::mpsc::channel();

    let subscription = cap.subscribe(
        unheard_notes(gid("notes")),
        Arc::new(move |number| {
            told.send(number).expect("the test listens");
        }),
    );
    assert!(
        fixture
            .services
            .wait_until_watching(true, std::time::Duration::from_secs(10)),
        "no watch"
    );
    fixture.services.copy(ClipboardChange {
        contents: vec![ClipContent::Text("copied".to_owned())],
        origin: ContentOrigin::default(),
    });

    let number = numbers.try_recv().expect("the gadget is told");
    assert!(cap.take().is_some(), "the copy waits for the gadget");
    cap.settle(number);
    assert!(cap.take().is_none());
    drop(subscription);
}

// =========================================================
// Registration
// =========================================================

#[test]
fn a_registered_gadgets_sql_storage_notes_on_the_gadgets_card() {
    let mut fixture = fixture();
    let context = fixture.context();

    fixture
        .host
        .register_with_caps(
            &gid("notes"),
            vec![CapRequest::SqlStorage {
                config: torchsnap_gadget_services::caps::SqlStorageConfig {
                    migrations: Vec::new(),
                    max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                },
            }],
            &context,
            None,
            |caps, links| {
                assert_eq!(links.notes.console().gadget(), Some("notes"));
                caps.sql_storage
                    .as_ref()
                    .expect("sql cap")
                    .host_notes()
                    .expect("the storage was built with the notes")
                    .set(HostNoteKind::SqlWorker, "A worker runs on");
                Ok(ShortcutGadget {
                    id: gid("notes"),
                    on_press: Default::default(),
                })
            },
            GadgetSourceKind::System,
        )
        .expect("registers");

    assert_eq!(
        notes_of(&fixture.host.status, &gid("notes")),
        [(HostNoteKind::SqlWorker, "A worker runs on".to_owned())]
    );
}

// `WasmGadgetBridge::new` compiles the gadget's WASM and fails on a
// corrupt or incompatible binary. That failure must reach the loader as
// an error, which logs it and moves on to the next gadget.
#[test]
fn a_failing_gadget_factory_yields_an_error_and_no_slot() {
    let mut fixture = fixture();
    let context = fixture.context();

    let result = fixture.host.register_with_caps::<ShortcutGadget, _>(
        &gid("broken"),
        vec![],
        &context,
        None,
        |_caps, _links| anyhow::bail!("compile WASM component"),
        GadgetSourceKind::User,
    );

    let error = result.expect_err("a failing factory registers nothing");
    assert_eq!(
        format!("{error:#}"),
        "build the slot of `broken`: construct the gadget: compile WASM component"
    );
    assert!(fixture.host.gadget_sources().is_empty());
}
