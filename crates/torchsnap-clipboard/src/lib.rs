// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's clipboard on macOS and Linux: watch the clipboard, read
//! the formats the clipboard history keeps, and write them back.
//!
//! On other targets the crate holds only these types, so a crate that
//! depends on it compiles everywhere.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod delivery;
mod error;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
// Compiled for the tests of every system, so that they run without a Mac.
#[cfg(any(target_os = "macos", test))]
mod macos_picture_types;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod marks;
mod watch_handle;

pub use error::ClipboardError;
#[cfg(target_os = "linux")]
pub use linux::{DataControlClipboard, X11Clipboard, XServer};
#[cfg(target_os = "macos")]
pub use macos::MacClipboard;
pub use watch_handle::WatchHandle;

use std::path::PathBuf;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::time::Duration;

/// How much one clipboard change may hold over all its formats. A format
/// that does not fit into what is left is missing from the change; the
/// formats are read in the order of [`ClipFormat`]. Over data-control the
/// formats arrive together, and past the bound the last ones are left out
/// first, even a small one.
pub const MAX_CHANGE_BYTES: usize = 512 * 1024 * 1024;

/// The longest name of a picture type that is read, and on Linux written. It
/// is the bound the gadget API has for the name.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
const MAX_TYPE_NAME_BYTES: usize = 255;

/// One format of the clipboard history, as the gadget stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipFormat {
    Text,
    Files,
    Html,
    Rtf,
    Image,
}

/// The format of a picture's bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Tiff,
    Bmp,
    /// Another picture type, by the name the system gives it: a media type
    /// on Linux, a uniform type identifier on macOS.
    Other(String),
}

/// One format of a clipboard change with its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipContent {
    Text(String),
    Html(String),
    Rtf(String),
    /// Absolute paths, as the system gives them. On Linux a path keeps
    /// its bytes, also when they are not UTF-8.
    Files(Vec<PathBuf>),
    /// A picture, as the bytes of its format. A read takes them as the type
    /// they are offered in says and does not look at them.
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
            ClipContent::Image { .. } => ClipFormat::Image,
        }
    }
}

/// One clipboard change, read completely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardChange {
    /// The formats that could be read, in the order of `ClipFormat`, each
    /// at most once. A format whose read was refused, timed out, did not
    /// fit into [`MAX_CHANGE_BYTES`] or came back empty is missing. Empty
    /// only when the origin is an own write or concealed: then nothing is
    /// read. A change none of whose formats could be read is not delivered.
    pub contents: Vec<ClipContent>,
    /// The marks of this change, read from the same offer (data-control)
    /// or owner (X11) as the formats, or checked against the same
    /// `changeCount` (macOS).
    pub origin: ContentOrigin,
}

/// What the writing app says about a clipboard change, beside the content
/// itself. A mark the system has no way to express reads as `false` or
/// `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentOrigin {
    /// Torchsnap wrote it with `write` and `WriteMarks::own_write`, which
    /// adds the own-write marker.
    pub own_write: bool,
    /// The writing app marked it as secret, as a password manager does.
    pub concealed: bool,
    /// The writing app marked it as short-lived, not meant for a history.
    pub transient: bool,
    /// The writing app made it up itself, without the user copying it.
    pub auto_generated: bool,
    /// The app that wrote it, where that app names itself: its bundle
    /// identifier on macOS.
    pub source_app: Option<String>,
}

/// The marks a write puts beside its content, so a watch reads them back
/// as the `ContentOrigin` of the change. With both set, macOS reports
/// both; on Linux the own-write marker wins and the hint is not read, so
/// only `own_write` is reported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriteMarks {
    /// Offer the own-write marker, so the history skips Torchsnap's own
    /// paste.
    pub own_write: bool,
    /// Mark the content as secret, as a password manager does.
    pub concealed: bool,
}

/// A clipboard backend: `DataControlClipboard` and `X11Clipboard` on
/// Linux, `MacClipboard` on macOS.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub trait Clipboard: Send + Sync {
    /// Calls `on_change` for every change after this call; the clipboard
    /// as it is now is not reported.
    fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError>;

    /// Puts `contents` on the clipboard with the types of `marks`. Empty
    /// `contents` is [`ClipboardError::NothingToWrite`].
    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> Result<(), ClipboardError>;

    /// Hands the content this process serves to the clipboard manager
    /// before the process quits, within `limit`. Only the X11 backend has
    /// a hand-off; the others do nothing.
    fn hand_off(&self, _limit: Duration) {}
}

/// What a watch calls for each change, on a thread of the crate.
pub type OnChange = Box<dyn FnMut(ClipboardChange) + Send>;
