// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Format Handling
//
// A capture is one clipboard change as the history stores it:
// its contents and the text its row shows. The history stores
// each content as bytes:
//   text, html, rtf  - UTF-8
//   files            - the raw bytes of the paths, separated by
//                      NUL, which no path contains
//   image            - PNG
// =========================================================

use std::borrow::Cow;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use clipboard_rs::common::RustImage;
use clipboard_rs::{Clipboard, ContentFormat};
use image::{ImageFormat, ImageReader};
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ClipFormat};

use super::schema::MAX_DISPLAY_TEXT_CHARS;

// =========================================================
// Captured Content
// =========================================================

/// One clipboard change as the history stores it.
pub struct Capture {
    /// Each format at most once.
    pub contents: Vec<ClipContent>,
    /// What the entry shows as text, capped at
    /// [`MAX_DISPLAY_TEXT_CHARS`].
    pub display_text: String,
    /// The app the content was copied from, where the system names it.
    pub source_app: Option<String>,
}

impl Capture {
    pub fn new(contents: Vec<ClipContent>, source_app: Option<String>) -> Self {
        Self {
            display_text: display_text(&contents),
            contents,
            source_app,
        }
    }

    /// The format that stands for the entry in the list, the detail and
    /// the statistics. Files come first, as a file manager also offers
    /// their paths as text and their icon as an image. Plain text comes
    /// last, as most copies carry it beside something richer.
    pub fn primary_format(&self) -> ClipFormat {
        [
            ClipFormat::Files,
            ClipFormat::Image,
            ClipFormat::Html,
            ClipFormat::Rtf,
        ]
        .into_iter()
        .find(|format| {
            self.contents
                .iter()
                .any(|content| content.format() == *format)
        })
        .unwrap_or(ClipFormat::Text)
    }
}

// =========================================================
// Stored bytes
// =========================================================

/// The bytes the history stores for `content`.
pub fn stored_bytes(content: &ClipContent) -> Cow<'_, [u8]> {
    match content {
        ClipContent::Text(text) | ClipContent::Html(text) | ClipContent::Rtf(text) => {
            Cow::Borrowed(text.as_bytes())
        }
        ClipContent::Files(paths) => Cow::Owned(
            paths
                .iter()
                .map(|path| path_bytes(path))
                .collect::<Vec<_>>()
                .join(&0),
        ),
        ClipContent::Image(png) => Cow::Borrowed(png),
    }
}

/// The content [`stored_bytes`] made `bytes` from.
pub fn content_from_stored(format: ClipFormat, bytes: Vec<u8>) -> ClipContent {
    match format {
        ClipFormat::Text => ClipContent::Text(stored_text(&bytes)),
        ClipFormat::Html => ClipContent::Html(stored_text(&bytes)),
        ClipFormat::Rtf => ClipContent::Rtf(stored_text(&bytes)),
        ClipFormat::Files => ClipContent::Files(stored_paths(&bytes)),
        ClipFormat::Image => ClipContent::Image(bytes),
    }
}

pub fn stored_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn stored_paths(bytes: &[u8]) -> Vec<PathBuf> {
    bytes.split(|byte| *byte == 0).map(path_from).collect()
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Cow<'_, [u8]> {
    use std::os::unix::ffi::OsStrExt as _;
    Cow::Borrowed(path.as_os_str().as_bytes())
}

#[cfg(unix)]
fn path_from(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt as _;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

// The crate has to compile on Windows, where no clipboard backend exists.
#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Cow<'_, [u8]> {
    Cow::Owned(path.to_string_lossy().into_owned().into_bytes())
}

#[cfg(not(unix))]
fn path_from(bytes: &[u8]) -> PathBuf {
    PathBuf::from(stored_text(bytes))
}

// =========================================================
// Capture
// =========================================================

/// All clipboard formats we know how to capture. Order does
/// not matter — every present format is read unconditionally.
const KNOWN_FORMATS: &[ContentFormat] = &[
    ContentFormat::Text,
    ContentFormat::Html,
    ContentFormat::Rtf,
    ContentFormat::Files,
    ContentFormat::Image,
];

/// Read all available formats from the clipboard.
pub fn extract_all_formats(clipboard: &impl Clipboard) -> Capture {
    let contents = KNOWN_FORMATS
        .iter()
        .filter(|format| clipboard.has((*format).clone()))
        .filter_map(|format| read_format(clipboard, format))
        .collect();
    Capture::new(contents, None)
}

/// Read a single format from the clipboard; `None` for one that is empty
/// or cannot be read.
fn read_format(clipboard: &impl Clipboard, content_format: &ContentFormat) -> Option<ClipContent> {
    let filled = |text: String| (!text.is_empty()).then_some(text);
    match content_format {
        ContentFormat::Text => filled(clipboard.get_text().ok()?).map(ClipContent::Text),
        ContentFormat::Html => filled(clipboard.get_html().ok()?).map(ClipContent::Html),
        ContentFormat::Rtf => filled(clipboard.get_rich_text().ok()?).map(ClipContent::Rtf),
        ContentFormat::Files => {
            let files = clipboard.get_files().ok()?;
            (!files.is_empty())
                .then(|| ClipContent::Files(files.into_iter().map(PathBuf::from).collect()))
        }
        ContentFormat::Image => {
            let image = clipboard.get_image().ok()?;
            if image.is_empty() {
                return None;
            }
            Some(ClipContent::Image(
                image.to_png().ok()?.get_bytes().to_vec(),
            ))
        }
        ContentFormat::Other(_) => None,
    }
}

// =========================================================
// Display text
//
// The display text comes from the contents of the capture, so
// the full-text index finds an entry only by text it holds.
// =========================================================

/// The text the entry of `contents` shows: the names of copied files,
/// else the text, else the size of an image. Files come before text, as a
/// file manager also offers their paths as text. Markup alone has none.
fn display_text(contents: &[ClipContent]) -> String {
    let find = |format| contents.iter().find(|content| content.format() == format);

    if let Some(ClipContent::Files(paths)) = find(ClipFormat::Files) {
        return truncate_display_text(&file_paths_to_display_text(paths));
    }
    if let Some(ClipContent::Text(text)) = find(ClipFormat::Text) {
        return truncate_display_text(text);
    }
    if let Some(ClipContent::Image(png)) = find(ClipFormat::Image) {
        let size = ImageReader::with_format(Cursor::new(png), ImageFormat::Png).into_dimensions();
        return match size {
            Ok((width, height)) => format!("Image ({width}×{height})"),
            Err(_) => "Image".to_owned(),
        };
    }
    String::new()
}

/// Cap display text at [`MAX_DISPLAY_TEXT_CHARS`].
fn truncate_display_text(text: &str) -> String {
    text.chars().take(MAX_DISPLAY_TEXT_CHARS).collect()
}

// =========================================================
// File Display
// =========================================================

/// Build a display string for a list of file paths.
///
/// Uses filenames (not full paths) to keep the display compact.
/// Single files show just the name, multiple files show the
/// count followed by the names.
fn file_paths_to_display_text(paths: &[PathBuf]) -> String {
    let names: Vec<Cow<'_, str>> = paths
        .iter()
        .map(|path| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
        })
        .collect();

    if let [name] = &names[..] {
        name.to_string()
    } else {
        format!("{} files: {}", names.len(), names.join(", "))
    }
}

// =========================================================
// Clipboard Content Conversion
// =========================================================

/// `contents` as clipboard-rs writes them. An image that is no PNG and a
/// path that is not UTF-8 are left out.
pub fn clipboard_rs_contents(contents: &[ClipContent]) -> Vec<clipboard_rs::ClipboardContent> {
    contents
        .iter()
        .filter_map(|content| {
            Some(match content {
                ClipContent::Text(text) => clipboard_rs::ClipboardContent::Text(text.clone()),
                ClipContent::Html(html) => clipboard_rs::ClipboardContent::Html(html.clone()),
                ClipContent::Rtf(rtf) => clipboard_rs::ClipboardContent::Rtf(rtf.clone()),
                ClipContent::Files(paths) => clipboard_rs::ClipboardContent::Files(
                    paths
                        .iter()
                        .filter_map(|path| path.to_str().map(str::to_owned))
                        .collect(),
                ),
                ClipContent::Image(png) => clipboard_rs::ClipboardContent::Image(
                    clipboard_rs::RustImageData::from_bytes(png).ok()?,
                ),
            })
        })
        .collect()
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
