// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use super::*;
use crate::clipboard::schema::MIGRATIONS;
use crate::clipboard::test_rig::FakeClipboard;
use crate::clipboard::view::ClipboardViews;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ContentOrigin};
use torchsnap_gadget_services::host_api::views::ErasedUi;
use torchsnap_storage::{FileStorage, SqlStorage};

fn state(dir: &std::path::Path) -> SharedState {
    SharedState {
        sql: SqlStorage::open(dir.join("clipboard.sqlite3"), MIGRATIONS)
            .expect("open the test database"),
        files: FileStorage::new(dir.join("files")),
    }
}

/// The history's host with its notifies recorded.
fn views() -> (Arc<ViewHost<HistoryView>>, Arc<Mutex<Vec<String>>>) {
    let views = ClipboardViews::host(
        Arc::default(),
        Arc::new(AtomicBool::new(true)),
        Arc::new(FakeClipboard::default()),
        crate::clipboard::preview::Previews::system(),
        Arc::default(),
    );
    let notified: Arc<Mutex<Vec<String>>> = Arc::default();
    let into = Arc::clone(&notified);
    views.bind(Arc::new(move |_session, text| {
        into.lock().expect("not poisoned").push(text.to_owned());
    }));
    (views, notified)
}

fn capture(text: &str) -> Capture {
    Capture::new(vec![ClipContent::Text(text.to_owned())], None)
}

#[test]
fn a_stored_copy_and_a_repeated_one_each_reload_the_open_histories() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = state(dir.path());
    let (views, notified) = views();

    store_capture(&state, &capture("hello"), &views).expect("stores");
    store_capture(&state, &capture("hello"), &views).expect("moves the entry to the top");

    let changed = r#"{"view":"history","message":"HistoryChanged"}"#.to_owned();
    assert_eq!(
        *notified.lock().expect("not poisoned"),
        [changed.clone(), changed]
    );
    assert_eq!(state.search_history(None).expect("reads").len(), 1);
}

#[test]
fn a_capture_that_cannot_be_stored_names_the_store_and_keeps_the_database_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = state(dir.path());
    state
        .sql
        .execute("DROP TABLE clipboard_entries", &[])
        .expect("drop the table");
    let (views, notified) = views();

    let error = store_capture(&state, &capture("hello"), &views).expect_err("the table is gone");

    let chain = format!("{error:#}");
    assert!(
        chain.starts_with("store the captured clipboard entry: "),
        "{chain}"
    );
    assert!(chain.contains("no such table"), "{chain}");
    assert!(notified.lock().expect("not poisoned").is_empty());
}

fn change(text: &str, origin: ContentOrigin) -> ClipboardChange {
    ClipboardChange {
        contents: vec![ClipContent::Text(text.to_owned())],
        origin,
    }
}

#[test]
fn own_and_concealed_changes_leave_no_entry_and_an_unmarked_one_does() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = state(dir.path());
    let (views, notified) = views();
    let unmarked = ContentOrigin::default;

    for origin in [
        ContentOrigin {
            own_write: true,
            ..unmarked()
        },
        ContentOrigin {
            concealed: true,
            ..unmarked()
        },
    ] {
        record_change(change("left out", origin), &state, &views);
    }
    assert!(state.search_history(None).expect("reads").is_empty());
    assert!(notified.lock().expect("not poisoned").is_empty());

    record_change(change("kept", unmarked()), &state, &views);
    assert_eq!(state.search_history(None).expect("reads").len(), 1);
}

/// Such a mark speaks of how the copy came to be, and the user may still
/// want it back.
#[test]
fn a_change_marked_as_transient_or_auto_generated_is_recorded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = state(dir.path());
    let (views, _) = views();

    for (text, origin) in [
        (
            "transient",
            ContentOrigin {
                transient: true,
                ..ContentOrigin::default()
            },
        ),
        (
            "auto-generated",
            ContentOrigin {
                auto_generated: true,
                ..ContentOrigin::default()
            },
        ),
    ] {
        record_change(change(text, origin), &state, &views);
    }

    assert_eq!(state.search_history(None).expect("reads").len(), 2);
}

#[test]
fn a_change_that_cannot_be_stored_is_logged_and_the_next_one_is_recorded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = state(dir.path());
    let (views, _) = views();
    state
        .sql
        .execute(
            "CREATE TRIGGER block BEFORE INSERT ON clipboard_entries
                 WHEN new.display_text = 'blocked'
                 BEGIN SELECT RAISE(ABORT, 'full'); END",
            &[],
        )
        .expect("create the blocking trigger");

    let records = torchsnap_test_support::log_capture::capture(|| {
        record_change(change("blocked", ContentOrigin::default()), &state, &views);
    });
    record_change(change("next", ContentOrigin::default()), &state, &views);

    assert!(
        records.iter().any(|record| {
            record.level == log::Level::Warn
                && record
                    .message
                    .starts_with("clipboard: process change failed: ")
                && record.message.contains("full")
        }),
        "{records:?}"
    );
    let history = state.search_history(None).expect("reads");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].display_text, "next");
}
