// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The macOS pasteboard: clipboard-rs reads and writes the formats,
//! `NSPasteboard` gives the marks and the `changeCount` the watch polls.

mod marks;

use crate::delivery::Delivery;
use crate::marks::reads_content;
use crate::watch_handle::WatchHandle;
use crate::{
    ClipContent, Clipboard, ClipboardChange, ClipboardError, ImageFormat, MAX_CHANGE_BYTES,
    OnChange, PNG_SIGNATURE, WriteMarks,
};
use clipboard_rs::common::RustImage;
use clipboard_rs::{Clipboard as _, ClipboardContent, ClipboardContext, ContentFormat};
use objc2_app_kit::NSPasteboard;
use objc2_foundation::NSString;
use objc2_uniform_type_identifiers::{UTType, UTTypeImage};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// How often the watch asks for `changeCount`, clipboard-rs's own
/// interval. macOS sends no notification for a pasteboard change.
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// The pasteboard type of a PNG, `NSPasteboardTypePNG`.
const PNG_TYPE: &str = "public.png";

/// The general pasteboard.
#[derive(Debug, Default)]
pub struct MacClipboard {
    _private: (),
}

impl MacClipboard {
    pub fn new() -> Self {
        MacClipboard::default()
    }
}

impl Clipboard for MacClipboard {
    fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
        // Read before `watch` returns, so a copy right after the call is
        // a change and not the starting point.
        let start_count = objc2::rc::autoreleasepool(|_| change_count());
        let delivery = Arc::new(Delivery::new(on_change));
        let stop = Arc::new(StopSignal::default());
        let thread_delivery = Arc::clone(&delivery);
        let thread_stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("clipboard-mac-watch".to_owned())
            .spawn(move || watch_loop(start_count, &thread_stop, &thread_delivery))
            .map_err(ClipboardError::ThreadStart)?;
        Ok(WatchHandle::new(move || {
            stop.stop();
            delivery.stop();
        }))
    }

    /// An image goes onto the pasteboard as the bytes it is given.
    /// clipboard-rs leaves out files that no longer exist.
    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> Result<(), ClipboardError> {
        let written = pasteboard_contents(contents, marks)?;
        context()?.set(written).map_err(ClipboardError::Pasteboard)
    }
}

/// The pasteboard entries of a write: the contents, the marks, and files
/// last. clipboard-rs puts files on the pasteboard as soon as it reaches
/// them and everything else in one item at the end, so a large content
/// after the files would leave them without their marks, for a poll to
/// find, while it is copied. `NothingToWrite` without any content, so
/// marks alone never replace what the pasteboard holds.
fn pasteboard_contents(
    contents: Vec<ClipContent>,
    marks: &WriteMarks,
) -> Result<Vec<ClipboardContent>, ClipboardError> {
    let mut written = contents
        .into_iter()
        .map(pasteboard_content)
        .collect::<Result<Vec<_>, _>>()?;
    if written.is_empty() {
        return Err(ClipboardError::NothingToWrite);
    }
    // A mark is a type without data, as the nspasteboard.org
    // conventions have it.
    written.extend(
        marks::mark_types(marks)
            .into_iter()
            .map(|mark| ClipboardContent::Other(mark.to_owned(), Vec::new())),
    );
    written.sort_by_key(|entry| matches!(entry, ClipboardContent::Files(_)));
    Ok(written)
}

/// A context per call: it holds the general pasteboard and nothing else.
fn context() -> Result<ClipboardContext, ClipboardError> {
    ClipboardContext::new().map_err(ClipboardError::Pasteboard)
}

/// The type a picture of `format` goes onto the pasteboard as.
fn picture_type_of(format: &ImageFormat) -> Result<&str, ClipboardError> {
    Ok(match format {
        ImageFormat::Png => PNG_TYPE,
        ImageFormat::Jpeg => "public.jpeg",
        ImageFormat::Webp => "org.webmproject.webp",
        ImageFormat::Gif => "com.compuserve.gif",
        ImageFormat::Tiff => "public.tiff",
        ImageFormat::Bmp => "com.microsoft.bmp",
        ImageFormat::Other(name) if is_picture_type(name) => name,
        ImageFormat::Other(name) => return Err(ClipboardError::NoPictureType(name.clone())),
    })
}

/// Whether the system knows `name` as a uniform type of a picture.
fn is_picture_type(name: &str) -> bool {
    UTType::typeWithIdentifier(&NSString::from_str(name)).is_some_and(|known| {
        // SAFETY: the framework sets this constant before any code of the app
        // runs and never changes it.
        known.conformsToType(unsafe { UTTypeImage })
    })
}

fn pasteboard_content(content: ClipContent) -> Result<ClipboardContent, ClipboardError> {
    Ok(match content {
        ClipContent::Text(text) => ClipboardContent::Text(text),
        ClipContent::Html(html) => ClipboardContent::Html(html),
        ClipContent::Rtf(rtf) => ClipboardContent::Rtf(rtf),
        // macOS file names are UTF-8, so the lossy conversion keeps them.
        ClipContent::Files(paths) => ClipboardContent::Files(
            paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        ),
        // Under its pasteboard type and not as `ClipboardContent::Image`,
        // which clipboard-rs decodes and encodes again.
        ClipContent::Image { format, bytes } => {
            ClipboardContent::Other(picture_type_of(&format)?.to_owned(), bytes)
        }
    })
}

// =========================================================================
// The watch thread
// =========================================================================

/// The stop of the watch: a flag under a mutex and the condvar the
/// thread waits on between polls.
#[derive(Default)]
struct StopSignal {
    stopped: Mutex<bool>,
    changed: Condvar,
}

impl StopSignal {
    fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_all();
    }

    /// Waits one poll interval; true once the watch is stopped.
    fn wait_stopped(&self, interval: Duration) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let (stopped, _) = self
            .changed
            .wait_timeout_while(stopped, interval, |stopped| !*stopped)
            .unwrap_or_else(PoisonError::into_inner);
        *stopped
    }
}

/// Polls `changeCount` from `start_count` on and reads each change. The
/// count is read again after the formats: when it moved, a newer copy
/// came in while they were read, and the next poll reads that one
/// instead of delivering a mix of both.
fn watch_loop(start_count: isize, stop: &StopSignal, delivery: &Delivery) {
    let mut last_count = start_count;
    let mut sequence: u64 = 0;
    while !stop.wait_stopped(POLL_INTERVAL) {
        // The thread has no run loop to drain autoreleased objects.
        objc2::rc::autoreleasepool(|_| {
            let count = change_count();
            if count == last_count {
                return;
            }
            let origin = marks::current_origin();
            let contents = if reads_content(&origin) {
                read_pasteboard()
            } else {
                Vec::new()
            };
            if change_count() != count {
                return;
            }
            last_count = count;
            // `clearContents`, as a password manager does after its
            // timeout, raises the count and leaves nothing to read.
            if reads_content(&origin) && contents.is_empty() {
                log::debug!("no format of the pasteboard change could be read");
                return;
            }
            sequence += 1;
            delivery.deliver(sequence, ClipboardChange { contents, origin });
        });
    }
}

fn change_count() -> isize {
    NSPasteboard::generalPasteboard().changeCount()
}

fn read_pasteboard() -> Vec<ClipContent> {
    match context() {
        Ok(clipboard) => read_contents(&clipboard, MAX_CHANGE_BYTES),
        Err(error) => {
            log::warn!("open the pasteboard: {error}");
            Vec::new()
        }
    }
}

/// The formats the history keeps. An empty value counts as missing.
///
/// An image is the PNG on the pasteboard, byte for byte, so that it pastes
/// as it was copied. clipboard-rs's image read decodes and encodes again,
/// so it only serves a pasteboard without a PNG, such as one with a TIFF.
///
/// The formats share `max_bytes` in the order they are read. clipboard-rs
/// returns a format whole, so one that does not fit into what is left is
/// read and then left out.
fn read_contents(clipboard: &impl clipboard_rs::Clipboard, max_bytes: usize) -> Vec<ClipContent> {
    let mut contents = Vec::new();
    let mut bytes_left = max_bytes;
    let mut keep = |content: ClipContent, bytes: usize| match bytes_left.checked_sub(bytes) {
        Some(left) => {
            bytes_left = left;
            contents.push(content);
        }
        None => log::warn!(
            "the {:?} of the pasteboard is {bytes} bytes and {bytes_left} are left of \
             {max_bytes}; the format is missing",
            content.format()
        ),
    };
    if clipboard.has(ContentFormat::Text)
        && let Some(text) = clipboard.get_text().ok().filter(|text| !text.is_empty())
    {
        let bytes = text.len();
        keep(ClipContent::Text(text), bytes);
    }
    if clipboard.has(ContentFormat::Files)
        && let Some(files) = clipboard.get_files().ok().filter(|files| !files.is_empty())
    {
        let bytes = files.iter().map(String::len).sum();
        keep(
            ClipContent::Files(files.into_iter().map(PathBuf::from).collect()),
            bytes,
        );
    }
    if clipboard.has(ContentFormat::Html)
        && let Some(html) = clipboard.get_html().ok().filter(|html| !html.is_empty())
    {
        let bytes = html.len();
        keep(ClipContent::Html(html), bytes);
    }
    if clipboard.has(ContentFormat::Rtf)
        && let Some(rtf) = clipboard.get_rich_text().ok().filter(|rtf| !rtf.is_empty())
    {
        let bytes = rtf.len();
        keep(ClipContent::Rtf(rtf), bytes);
    }
    if clipboard.has(ContentFormat::Image)
        && let Some(png) = copied_png(clipboard).or_else(|| converted_png(clipboard))
    {
        let bytes = png.len();
        keep(
            ClipContent::Image {
                format: ImageFormat::Png,
                bytes: png,
            },
            bytes,
        );
    }
    contents
}

fn copied_png(clipboard: &impl clipboard_rs::Clipboard) -> Option<Vec<u8>> {
    clipboard
        .get_buffer(PNG_TYPE)
        .ok()
        .filter(|bytes| bytes.starts_with(PNG_SIGNATURE))
}

fn converted_png(clipboard: &impl clipboard_rs::Clipboard) -> Option<Vec<u8>> {
    clipboard
        .get_image()
        .ok()
        .filter(|image| !image.is_empty())
        .and_then(|image| image.to_png().ok())
        .map(|png| png.get_bytes().to_vec())
        .filter(|png| !png.is_empty())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
