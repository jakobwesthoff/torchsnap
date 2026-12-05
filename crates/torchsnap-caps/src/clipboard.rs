// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// ClipboardCap
//
// Write-only clipboard capability. The writer closure wraps
// the platform clipboard API. Read access is intentionally
// not exposed — see the `clipboard` interface doc in the
// WIT file.
// =========================================================

use torchsnap_host_api::host::HostError;

#[derive(Debug, thiserror::Error)]
pub enum ClipboardCapError {
    #[error("clipboard backend failure")]
    BackendFailure(#[source] HostError),
}

impl ClipboardCapError {
    /// The text of the WIT variant's payload. The host's chain is part
    /// of it, so a gadget sees what the clipboard backend reported.
    pub fn guest_message(&self) -> String {
        match self {
            Self::BackendFailure(error) => format!("write to clipboard: {}", error.reported()),
        }
    }
}

/// Platform clipboard write function: takes the text to write,
/// returns the host's error on failure.
type ClipboardWriter = Box<dyn Fn(&str) -> Result<(), HostError> + Send + Sync>;

pub struct ClipboardCap {
    writer: ClipboardWriter,
}

impl ClipboardCap {
    pub fn new(writer: ClipboardWriter) -> Self {
        Self { writer }
    }

    pub fn write_text(&self, text: &str) -> Result<(), ClipboardCapError> {
        (self.writer)(text).map_err(ClipboardCapError::BackendFailure)
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
