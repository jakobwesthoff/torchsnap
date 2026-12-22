// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The system clipboard, write only.
//!
//! Reading it is not offered: a gadget that could read the clipboard could
//! read what the user copied in other apps.
//!
//! The manifest needs `clipboard = true` under `[permissions]`. Without it
//! the host does not start the gadget.

use crate::torchsnap::host::clipboard as wit;

wit_error! {
    mirrors wit::ClipboardError;
    /// Why a write to the clipboard failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ClipboardError {
        /// A rule of the host forbids the write. Reserved for the user-activation
        /// rule (a write outside the window after a key press); this host does
        /// not give it yet.
        Denied(why: String) => "the clipboard write is not permitted: {why}",
        /// The clipboard backend failed. The text is its diagnostic.
        Other(why: String) => "{why}",
    }
}

/// Put `text` on the clipboard.
pub fn write_text(text: &str) -> Result<(), ClipboardError> {
    crate::imports::clipboard::write_text(text).map_err(Into::into)
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
