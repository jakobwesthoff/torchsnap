// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// ClipboardCap
//
// Write-only clipboard capability. The writer closure wraps
// the platform clipboard API. Read access is intentionally
// not exposed, see the `clipboard` interface doc in the
// WIT file.
// =========================================================

use crate::host_api::clipboard::{ClipContent, WriteMarks};
use crate::host_api::host::HostError;

#[derive(Debug, thiserror::Error)]
pub enum ClipboardCapError {
    /// A rule of the host forbids the write.
    #[error("permission denied: {0}")]
    Denied(String),
    /// The gadget passed content the clipboard does not take. The text
    /// says what is wrong with it.
    #[error("{0}")]
    Refused(String),
    #[error("clipboard backend failure")]
    BackendFailure(#[source] HostError),
}

impl ClipboardCapError {
    /// The text of the WIT variant's payload. The host's chain is part
    /// of it, so a gadget sees what the clipboard backend reported.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied(reason) | Self::Refused(reason) => reason.clone(),
            Self::BackendFailure(error) => format!("write to clipboard: {}", error.reported()),
        }
    }
}

/// Platform clipboard write function: puts the contents on the clipboard
/// as one copy, returns the host's error on failure.
type ClipboardWriter =
    Box<dyn Fn(Vec<ClipContent>, &WriteMarks) -> Result<(), HostError> + Send + Sync>;

pub struct ClipboardCap {
    writer: ClipboardWriter,
}

impl ClipboardCap {
    pub fn new(writer: ClipboardWriter) -> Self {
        Self { writer }
    }

    /// Puts `contents` on the clipboard as one copy, unless one of them is
    /// malformed.
    pub fn write(
        &self,
        contents: Vec<ClipContent>,
        marks: &WriteMarks,
    ) -> Result<(), ClipboardCapError> {
        contents.iter().try_for_each(check)?;
        (self.writer)(contents, marks).map_err(ClipboardCapError::BackendFailure)
    }
}

/// Other apps receive the bytes as `image/png` and the paths as file URLs,
/// so neither may be something else.
fn check(content: &ClipContent) -> Result<(), ClipboardCapError> {
    match content {
        ClipContent::Image(bytes)
            if !matches!(image::guess_format(bytes), Ok(image::ImageFormat::Png)) =>
        {
            Err(ClipboardCapError::Refused("the image is not a PNG".into()))
        }
        ClipContent::Files(paths) => match paths.iter().find(|path| !path.is_absolute()) {
            Some(relative) => Err(ClipboardCapError::Refused(format!(
                "the path {relative:?} is not absolute"
            ))),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
