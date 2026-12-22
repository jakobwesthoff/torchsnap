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
        /// The clipboard backend failed, or the host refused the content,
        /// such as an image that is no PNG. The text says why.
        Other(why: String) => "{why}",
    }
}

/// One format of a write with its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipContent {
    /// Plain text.
    Text(String),
    Html(String),
    Rtf(String),
    /// Absolute paths. The host refuses a relative one.
    Files(Vec<String>),
    /// The bytes of a PNG. The host refuses any other image.
    Image(Vec<u8>),
}

/// What a write tells clipboard managers about its content. The default
/// sets no mark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteMarks {
    /// Torchsnap's clipboard history leaves this write out.
    pub own_write: bool,
    /// The content is secret, such as a password. Torchsnap's clipboard
    /// history and other managers that respect the mark leave it out.
    pub concealed: bool,
}

impl From<ClipContent> for wit::ClipContent {
    fn from(content: ClipContent) -> Self {
        match content {
            ClipContent::Text(text) => Self::Text(text),
            ClipContent::Html(html) => Self::Html(html),
            ClipContent::Rtf(rtf) => Self::Rtf(rtf),
            ClipContent::Files(paths) => Self::Files(paths),
            ClipContent::Image(png) => Self::Image(png),
        }
    }
}

impl From<wit::ClipContent> for ClipContent {
    fn from(content: wit::ClipContent) -> Self {
        match content {
            wit::ClipContent::Text(text) => Self::Text(text),
            wit::ClipContent::Html(html) => Self::Html(html),
            wit::ClipContent::Rtf(rtf) => Self::Rtf(rtf),
            wit::ClipContent::Files(paths) => Self::Files(paths),
            wit::ClipContent::Image(png) => Self::Image(png),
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

/// Put `contents` on the clipboard as one copy, each format at most once.
/// The app the user pastes into picks the format it takes.
pub fn write(contents: Vec<ClipContent>, marks: WriteMarks) -> Result<(), ClipboardError> {
    let contents: Vec<wit::ClipContent> = contents.into_iter().map(Into::into).collect();
    crate::imports::clipboard::write(&contents, marks.into()).map_err(Into::into)
}

/// Put `text` on the clipboard, without a mark.
pub fn write_text(text: &str) -> Result<(), ClipboardError> {
    write(
        vec![ClipContent::Text(text.to_owned())],
        WriteMarks::default(),
    )
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
