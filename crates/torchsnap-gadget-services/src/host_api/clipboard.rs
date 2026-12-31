// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The content of the clipboard and its marks, as the host and the
//! gadgets hand them to each other.

use std::path::PathBuf;

pub use torchsnap_gadget_ui::clipboard::ClipFormat;
pub use torchsnap_gadget_ui::images::ImageFormat;

/// One format with its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipContent {
    Text(String),
    Html(String),
    Rtf(String),
    /// Absolute paths. On Linux a path keeps its bytes, also when they are
    /// not UTF-8.
    Files(Vec<PathBuf>),
    /// A picture, as the bytes of its format.
    Image {
        format: ImageFormat,
        bytes: Vec<u8>,
    },
}

impl ClipContent {
    pub fn format(&self) -> ClipFormat {
        match self {
            ClipContent::Text(_) => ClipFormat::Text,
            ClipContent::Html(_) => ClipFormat::Html,
            ClipContent::Rtf(_) => ClipFormat::Rtf,
            ClipContent::Files(_) => ClipFormat::Files,
            ClipContent::Image { format, .. } => ClipFormat::Image(format.clone()),
        }
    }
}

/// One change of the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardChange {
    /// The formats that could be read, each at most once. Empty only when
    /// the origin is an own write or concealed.
    pub contents: Vec<ClipContent>,
    pub origin: ContentOrigin,
}

/// What is known about where a change comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentOrigin {
    /// Torchsnap wrote it with [`WriteMarks::own_write`].
    pub own_write: bool,
    /// The writing app marked it as secret, as a password manager does.
    pub concealed: bool,
    /// The writing app marked it as meant for this moment only.
    pub transient: bool,
    /// The writing app marked it as made without the user copying.
    pub auto_generated: bool,
    /// The bundle identifier of the app that wrote it, where that app
    /// names itself.
    pub source_app: Option<String>,
}

/// The marks a write puts beside its content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriteMarks {
    /// Torchsnap's own paste, which the clipboard history skips.
    pub own_write: bool,
    /// Mark the content as secret, as a password manager does.
    pub concealed: bool,
}

/// What a watch calls for each change, on a thread of its own.
pub type OnChange = Box<dyn FnMut(ClipboardChange) + Send>;

/// Stops its watch when dropped. The drop waits for a callback that runs
/// at that moment, so never drop it while holding a lock the callback
/// takes, nor inside the callback: both deadlock.
#[must_use = "dropping the handle ends the watch"]
pub struct WatchHandle {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl WatchHandle {
    /// A handle whose drop calls `stop`.
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        WatchHandle {
            stop: Some(Box::new(stop)),
        }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}
