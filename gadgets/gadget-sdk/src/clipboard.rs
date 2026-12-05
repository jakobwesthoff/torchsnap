// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The system clipboard, write only.
//!
//! Reading it is not offered: a gadget that could read the clipboard could
//! read what the user copied in other apps.

use std::fmt;

use crate::torchsnap::host::clipboard as wit;

/// Why a write to the clipboard failed.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    /// A rule of the host forbids the write. Reserved for the user-activation
    /// rule (a write outside the window after a key press); this host does
    /// not give it yet.
    PermissionDenied(String),
    /// The clipboard backend failed. The text is its diagnostic.
    Other(String),
}

impl From<wit::ClipboardError> for ClipboardError {
    fn from(error: wit::ClipboardError) -> Self {
        match error {
            wit::ClipboardError::PermissionDenied(why) => Self::PermissionDenied(why),
            wit::ClipboardError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied(why) => {
                write!(f, "the clipboard write is not permitted: {why}")
            }
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ClipboardError {}

/// Put `text` on the clipboard.
pub fn write_text(text: &str) -> Result<(), ClipboardError> {
    crate::imports::clipboard::write_text(text).map_err(Into::into)
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
