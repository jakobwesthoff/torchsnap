// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Watcher
//
// What a clipboard change becomes in the history. The system
// clipboard calls `record_change` on its own thread.
// =========================================================

use anyhow::{Context as _, Result};
use torchsnap_gadget_services::host_api::clipboard::ClipboardChange;
use torchsnap_gadget_services::host_api::views::ViewHost;

use super::formats::Capture;
use super::storage::SharedState;
use super::view::{HistoryMsg, HistoryView};

/// Store `change` in the history, unless it is Torchsnap's own paste or an
/// app marked it as concealed, as a password manager does.
pub(super) fn record_change(
    change: ClipboardChange,
    state: &SharedState,
    views: &ViewHost<HistoryView>,
) {
    if change.origin.own_write || change.origin.concealed {
        return;
    }
    let capture = Capture::new(change.contents, change.origin.source_app);
    if let Err(error) = store_capture(state, &capture, views) {
        log::warn!("clipboard: process change failed: {error:#}");
    }
}

/// Store a capture as a new history entry, or move the entry with the
/// same content to the top, and tell the open histories either way.
pub(super) fn store_capture(
    state: &SharedState,
    capture: &Capture,
    views: &ViewHost<HistoryView>,
) -> Result<()> {
    let id = ulid::Ulid::generate().to_string().to_lowercase();
    state
        .store_entry(&id, capture)
        .context("store the captured clipboard entry")?;
    views.notify_all(&HistoryMsg::HistoryChanged);

    Ok(())
}

#[cfg(test)]
#[path = "watcher_tests.rs"]
mod tests;
