// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The system clipboard, write only.
//!
//! A gadget cannot read what the clipboard holds. To get each new copy the
//! user makes, use [`crate::clipboard_watch`], which has a permission of its
//! own.
//!
//! The manifest needs `clipboard = true` under `[permissions]`. Without it
//! the host does not start the gadget.

use std::io::Read as _;

use torchsnap_gadget_ui::clipboard::{decode_paths, encode_paths};
use torchsnap_gadget_ui::limits::MAX_FILE_LIST_BYTES;

use crate::blobs::{Blob, BlobError};
use crate::torchsnap::host::clipboard as wit;

pub use torchsnap_gadget_ui::clipboard::ClipFormat;

use crate::images::ImageFormat;

wit_error! {
    mirrors wit::ClipboardError;
    /// Why a write to the clipboard failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ClipboardError {
        /// The write did not follow a user action within 30 seconds. A task
        /// counts from the action that started it, and a sleep or a timer
        /// has none.
        Denied(why: String) => "the clipboard write is not permitted: {why}",
        /// The clipboard backend failed, or the host refused the content,
        /// such as a picture without content. The text says why.
        Other(why: String) => "{why}",
    }
}

/// One format of a copy, such as text or an image, with its content. [`write()`]
/// takes a list of them.
///
/// Use [`ClipItem::new`] for a [`Blob`] the gadget already holds. The other
/// constructors make a blob from what you pass them, with the limits of
/// [`Blob::from_bytes`].
pub struct ClipItem {
    format: ClipFormat,
    content: Blob,
}

impl ClipItem {
    /// `content` as `format`, for a blob the gadget already holds.
    pub fn new(format: ClipFormat, content: Blob) -> Self {
        Self { format, content }
    }

    /// Plain text.
    pub fn text(text: &str) -> Self {
        Self::new(ClipFormat::Text, Blob::from_bytes(text.as_bytes()))
    }

    pub fn html(html: &str) -> Self {
        Self::new(ClipFormat::Html, Blob::from_bytes(html.as_bytes()))
    }

    pub fn rtf(rtf: &str) -> Self {
        Self::new(ClipFormat::Rtf, Blob::from_bytes(rtf.as_bytes()))
    }

    /// Files by their absolute paths. The host refuses a relative one.
    pub fn files(paths: &[impl AsRef<str>]) -> Self {
        let paths: Vec<&str> = paths.iter().map(AsRef::as_ref).collect();
        Self::new(ClipFormat::Files, Blob::from_bytes(&encode_paths(&paths)))
    }

    /// A picture, as the bytes of `format`. The host does not look into the
    /// bytes: they are pasted as they are, under the format you name. A name
    /// in [`ImageFormat::Other`] has to be one the system takes for a picture
    /// type.
    pub fn image(format: ImageFormat, bytes: &[u8]) -> Self {
        Self::new(ClipFormat::Image(format), Blob::from_bytes(bytes))
    }

    pub fn format(&self) -> &ClipFormat {
        &self.format
    }

    pub fn content(&self) -> &Blob {
        &self.content
    }

    /// The content as a text. Content of more than `max_bytes` bytes fails
    /// with [`BlobError::TooLarge`] before any of it is read. A copy can hold
    /// more than a gadget's memory takes, so pass the most your gadget wants
    /// to hold.
    pub fn read_text(&self, max_bytes: u64) -> Result<String, BlobError> {
        String::from_utf8(self.read_whole(max_bytes)?)
            .map_err(|_| BlobError::Other("the content is not UTF-8".to_owned()))
    }

    /// The paths of a copy of files. A list of more than 8 MiB fails with
    /// [`BlobError::TooLarge`], as no copy holds a longer one.
    pub fn read_paths(&self) -> Result<Vec<String>, BlobError> {
        let bytes = self.read_whole(MAX_FILE_LIST_BYTES)?;
        let paths = decode_paths(&bytes).map_err(|error| BlobError::Other(error.to_string()))?;
        Ok(paths.into_iter().map(str::to_owned).collect())
    }

    fn read_whole(&self, max_bytes: u64) -> Result<Vec<u8>, BlobError> {
        if self.content.size_bytes() > max_bytes {
            return Err(BlobError::TooLarge(max_bytes));
        }
        let mut bytes = Vec::new();
        self.content
            .reader()
            .read_to_end(&mut bytes)
            .map_err(|error| {
                error
                    .downcast::<BlobError>()
                    .unwrap_or_else(|error| BlobError::Other(error.to_string()))
            })?;
        Ok(bytes)
    }
}

/// What a write tells clipboard managers about its content. The default
/// sets no mark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteMarks {
    /// Torchsnap's clipboard history leaves this write out, and no gadget
    /// with `clipboard-watch` hears of it.
    pub own_write: bool,
    /// The content is secret, such as a password. Torchsnap's clipboard
    /// history and other managers that respect the mark leave it out, and no
    /// gadget with `clipboard-watch` hears of it.
    pub concealed: bool,
}

impl From<ClipFormat> for wit::ClipFormat {
    fn from(format: ClipFormat) -> Self {
        match format {
            ClipFormat::Text => Self::Text,
            ClipFormat::Files => Self::Files,
            ClipFormat::Html => Self::Html,
            ClipFormat::Rtf => Self::Rtf,
            ClipFormat::Image(format) => Self::Image(format.into()),
        }
    }
}

impl From<wit::ClipFormat> for ClipFormat {
    fn from(format: wit::ClipFormat) -> Self {
        match format {
            wit::ClipFormat::Text => Self::Text,
            wit::ClipFormat::Files => Self::Files,
            wit::ClipFormat::Html => Self::Html,
            wit::ClipFormat::Rtf => Self::Rtf,
            wit::ClipFormat::Image(format) => Self::Image(format.into()),
        }
    }
}

impl From<WriteMarks> for wit::WriteMarks {
    fn from(marks: WriteMarks) -> Self {
        Self {
            own_write: marks.own_write,
            concealed: marks.concealed,
        }
    }
}

impl From<wit::WriteMarks> for WriteMarks {
    fn from(marks: wit::WriteMarks) -> Self {
        Self {
            own_write: marks.own_write,
            concealed: marks.concealed,
        }
    }
}

/// Put `contents` on the clipboard as one copy. The app the user pastes into
/// picks the format it takes. The host refuses an empty list, a format listed
/// twice, content that does not fit its format, a list of files of more than
/// 8 MiB and more than 512 MiB together.
pub fn write(contents: &[ClipItem], marks: WriteMarks) -> Result<(), ClipboardError> {
    let items: Vec<_> = contents
        .iter()
        .map(|item| crate::imports::clipboard::WriteItem {
            format: item.format.clone().into(),
            content: &item.content.inner,
        })
        .collect();
    crate::imports::clipboard::write(&items, marks.into()).map_err(Into::into)
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
