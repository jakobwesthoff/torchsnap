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
use torchsnap_gadget_services::host_api::views::ViewHost;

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
#[path = "watcher_tests.rs"]
mod tests;
