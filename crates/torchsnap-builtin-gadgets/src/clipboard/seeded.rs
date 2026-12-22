// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Seeded Clipboard History
//
// The clipboard gadget over a history that was written before the
// gadget started, for pictures and tests that need a history without a
// system clipboard to copy from. The gadget watches nothing: the system
// clipboard of the machine that renders a picture would otherwise put
// whatever its user copies meanwhile into the history.
// =========================================================

use std::sync::Arc;

use anyhow::{Context as _, Result};
use torchsnap_gadget_services::host_api::clipboard::ClipContent;
use torchsnap_storage::SqlValue;

use super::formats::Capture;
use super::storage::SharedState;
use super::{ClipboardGadget, ClipboardOrigin, ProvisionedCaps};

/// One entry of a seeded history.
pub struct SeededEntry {
    /// The text the row shows.
    pub display_text: String,
    pub contents: Vec<ClipContent>,
    /// How long before the gadget enables the entry was copied.
    pub minutes_ago: u32,
}

impl ClipboardGadget {
    /// The gadget with `entries` in its history once it is enabled. It
    /// watches no system clipboard and runs no retention cleanup.
    pub fn seeded(
        caps: Arc<ProvisionedCaps>,
        platform: impl ClipboardOrigin + 'static,
        entries: Vec<SeededEntry>,
    ) -> Self {
        Self {
            open_clipboard: || Ok(None),
            seed: entries,
            ..Self::new(caps, platform)
        }
    }
}

/// Writes `entries` into `state` through the store the watcher writes
/// through, then dates each one back: the store stamps an entry with the
/// moment it is written, and a history whose entries are all that old
/// says nothing about how the list shows time.
pub(super) fn plant(state: &SharedState, entries: &[SeededEntry]) -> Result<()> {
    for entry in entries {
        let id = ulid::Ulid::generate().to_string().to_lowercase();
        let capture = Capture {
            contents: entry.contents.clone(),
            display_text: entry.display_text.clone(),
            source_app: None,
        };
        state
            .store_entry(&id, &capture)
            .with_context(|| format!("store the seeded entry {:?}", entry.display_text))?;
        state
            .sql
            .execute(
                "UPDATE clipboard_entries
                 SET captured_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2)
                 WHERE id = ?1",
                &[
                    SqlValue::from(id.as_str()),
                    SqlValue::from(format!("-{} minutes", entry.minutes_ago)),
                ],
            )
            .with_context(|| format!("date the seeded entry {:?} back", entry.display_text))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "seeded_tests.rs"]
mod tests;
