// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::AtomicBool;

use super::*;
use crate::gadgets::clipboard::formats::CapturedFormat;
use crate::gadgets::clipboard::schema::MIGRATION_001;
use crate::gadgets::clipboard::view::ClipboardViews;
use crate::storage::{FileStorage, SqlStorage};
use crate::views::ErasedUi;

struct QuietClipboard;

impl ClipboardPlatform for QuietClipboard {
    fn is_sensitive(&self) -> bool {
        false
    }

    fn is_self_written(&self) -> bool {
        false
    }

    fn ownership_marker(&self) -> Option<clipboard_rs::ClipboardContent> {
        None
    }
}

fn state(dir: &std::path::Path) -> SharedState {
    SharedState {
        sql: SqlStorage::open(dir.join("clipboard.sqlite3"), &[MIGRATION_001])
            .expect("open the test database"),
        files: FileStorage::new(dir.join("files")),
    }
}

/// The history's host with its notifies recorded.
fn views() -> (Arc<ViewHost<HistoryView>>, Arc<Mutex<Vec<String>>>) {
    let views = ClipboardViews::host(
        Arc::default(),
        Arc::new(AtomicBool::new(true)),
        Arc::new(QuietClipboard),
        Arc::new(|_| {}),
        crate::gadgets::clipboard::preview::Previews::system(),
        Arc::default(),
    );
    let notified: Arc<Mutex<Vec<String>>> = Arc::default();
    let into = Arc::clone(&notified);
    views.bind(Arc::new(move |_session, text| {
        into.lock().expect("not poisoned").push(text.to_owned());
    }));
    (views, notified)
}

fn capture(text: &str) -> formats::CaptureResult {
    formats::CaptureResult {
        formats: vec![CapturedFormat {
            format: "text".into(),
            data: text.as_bytes().to_vec(),
        }],
        display_text: text.into(),
    }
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
