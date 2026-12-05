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
mod tests {
    use super::*;
    use crate::torchsnap::host::clipboard::ClipboardError as Wit;

    #[test]
    fn each_case_of_the_host_error_arrives_as_its_own() {
        assert_eq!(
            ClipboardError::from(Wit::PermissionDenied("no".into())),
            ClipboardError::PermissionDenied("no".into())
        );
        assert_eq!(
            ClipboardError::from(Wit::Other("busy".into())),
            ClipboardError::Other("busy".into())
        );
    }

    #[test]
    fn the_error_says_what_the_host_said() {
        assert_eq!(ClipboardError::Other("busy".into()).to_string(), "busy");
        assert_eq!(
            ClipboardError::PermissionDenied("later".into()).to_string(),
            "the clipboard write is not permitted: later"
        );
    }

    #[test]
    fn a_write_reaches_the_clipboard_of_the_fakes() {
        let fakes = crate::testing::fakes();
        write_text("copied").expect("the fake takes it");
        assert_eq!(fakes.clipboard_text().as_deref(), Some("copied"));
    }

    #[test]
    fn a_failing_clipboard_is_an_other_error() {
        let fakes = crate::testing::fakes();
        fakes.fail_clipboard(true);
        assert!(matches!(write_text("x"), Err(ClipboardError::Other(_))));
    }
}
