// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Watcher
//
// Background handler that responds to clipboard changes,
// captures all available formats, stores the entry, and tells
// the open histories so they reload.
// =========================================================

use std::sync::Arc;
use std::sync::Mutex;

use anyhow::{Context as _, Result};
use clipboard_rs::{ClipboardContext, ClipboardHandler};

use crate::platform::clipboard::ClipboardPlatform;
use crate::views::ViewHost;

use super::WatcherLifecycle;
use super::formats;
use super::storage::SharedState;
use super::view::{HistoryMsg, HistoryView};

// =========================================================
// WatcherHandler
// =========================================================

/// Clipboard change handler passed to clipboard-rs.
///
/// On each change: checks platform flags (self-written,
/// sensitive), extracts all formats via `formats::extract_all_formats`,
/// stores the entry, and tells the open histories.
pub struct WatcherHandler {
    pub platform: Arc<dyn ClipboardPlatform>,
    pub state: Arc<SharedState>,
    pub views: Arc<ViewHost<HistoryView>>,
    pub shutdown: Arc<Mutex<WatcherLifecycle>>,
    pub clipboard: ClipboardContext,
}

impl ClipboardHandler for WatcherHandler {
    fn on_clipboard_change(&mut self) {
        // Check if the watcher has been stopped (disabled or
        // app shutting down).
        {
            let lc = self.shutdown.lock().expect("lifecycle not poisoned");
            if !lc.running || lc.app_shutting_down {
                return;
            }
        }

        // Skip our own writes and sensitive content (e.g.,
        // password manager entries).
        if self.platform.is_self_written() || self.platform.is_sensitive() {
            return;
        }

        if let Err(e) = self.process_clipboard_change() {
            log::warn!("clipboard: process change failed: {e:#}");
        }
    }
}

impl WatcherHandler {
    fn process_clipboard_change(&mut self) -> Result<()> {
        let result = formats::extract_all_formats(&self.clipboard);

        // Nothing captured — skip.
        if result.formats.is_empty() {
            return Ok(());
        }

        store_capture(&self.state, &result, &self.views)
    }
}

/// Store a capture as a new history entry, or move the entry with the
/// same content to the top, and tell the open histories either way.
pub(super) fn store_capture(
    state: &SharedState,
    capture: &formats::CaptureResult,
    views: &ViewHost<HistoryView>,
) -> Result<()> {
    let id = ulid::Ulid::generate().to_string().to_lowercase();
    state
        .store_entry(&id, &capture.display_text, &capture.formats)
        .context("store the captured clipboard entry")?;
    views.notify_all(&HistoryMsg::HistoryChanged);

    Ok(())
}

#[cfg(test)]
mod tests {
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

        let error =
            store_capture(&state, &capture("hello"), &views).expect_err("the table is gone");

        let chain = format!("{error:#}");
        assert!(
            chain.starts_with("store the captured clipboard entry: "),
            "{chain}"
        );
        assert!(chain.contains("no such table"), "{chain}");
        assert!(notified.lock().expect("not poisoned").is_empty());
    }
}
