// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The macOS pasteboard: clipboard-rs reads and writes the formats,
//! `NSPasteboard` gives the marks and the `changeCount` the watch polls.

mod marks;

use crate::delivery::Delivery;
use crate::marks::reads_content;
use crate::watch_handle::WatchHandle;
use crate::{ClipContent, Clipboard, ClipboardChange, ClipboardError, OnChange, WriteMarks};
use clipboard_rs::common::RustImage;
use clipboard_rs::{
    Clipboard as _, ClipboardContent, ClipboardContext, ContentFormat, RustImageData,
};
use objc2_app_kit::NSPasteboard;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// How often the watch asks for `changeCount`, clipboard-rs's own
/// interval. macOS sends no notification for a pasteboard change.
const POLL_INTERVAL: Duration = Duration::from_millis(500);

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

    /// An image whose bytes do not decode is left out; clipboard-rs
    /// leaves out files that no longer exist.
    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> Result<(), ClipboardError> {
        let written = pasteboard_contents(contents, marks)?;
        context()?.set(written).map_err(ClipboardError::Pasteboard)
    }
}

/// The pasteboard entries of a write: the contents that convert, the
/// marks, and files last. clipboard-rs puts files on the pasteboard as
/// soon as it reaches them and everything else in one item at the end, so
/// a slow image between the two would leave files without their marks for
/// a poll to find. `NothingToWrite` when no content is left, so marks alone
/// never replace what the pasteboard holds.
fn pasteboard_contents(
    contents: Vec<ClipContent>,
    marks: &WriteMarks,
) -> Result<Vec<ClipboardContent>, ClipboardError> {
    let mut written: Vec<ClipboardContent> = contents
        .into_iter()
        .filter_map(pasteboard_content)
        .collect();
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

fn pasteboard_content(content: ClipContent) -> Option<ClipboardContent> {
    match content {
        ClipContent::Text(text) => Some(ClipboardContent::Text(text)),
        ClipContent::Html(html) => Some(ClipboardContent::Html(html)),
        ClipContent::Rtf(rtf) => Some(ClipboardContent::Rtf(rtf)),
        // macOS file names are UTF-8, so the lossy conversion keeps them.
        ClipContent::Files(paths) => Some(ClipboardContent::Files(
            paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        )),
        ClipContent::Image(png) => match RustImageData::from_bytes(&png) {
            Ok(image) => Some(ClipboardContent::Image(image)),
            Err(error) => {
                log::warn!("the image of a write does not decode: {error}; it is left out");
                None
            }
        },
    }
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
        Ok(clipboard) => read_contents(&clipboard),
        Err(error) => {
            log::warn!("open the pasteboard: {error}");
            Vec::new()
        }
    }
}

/// The formats the history keeps, read as the gadget read them before
/// this crate: clipboard-rs's PNG conversion keeps the bytes, and so the
/// hashes, of existing entries. An empty value counts as missing.
fn read_contents(clipboard: &impl clipboard_rs::Clipboard) -> Vec<ClipContent> {
    let mut contents = Vec::new();
    if clipboard.has(ContentFormat::Text)
        && let Some(text) = clipboard.get_text().ok().filter(|text| !text.is_empty())
    {
        contents.push(ClipContent::Text(text));
    }
    if clipboard.has(ContentFormat::Html)
        && let Some(html) = clipboard.get_html().ok().filter(|html| !html.is_empty())
    {
        contents.push(ClipContent::Html(html));
    }
    if clipboard.has(ContentFormat::Rtf)
        && let Some(rtf) = clipboard.get_rich_text().ok().filter(|rtf| !rtf.is_empty())
    {
        contents.push(ClipContent::Rtf(rtf));
    }
    if clipboard.has(ContentFormat::Files)
        && let Some(files) = clipboard.get_files().ok().filter(|files| !files.is_empty())
    {
        contents.push(ClipContent::Files(
            files.into_iter().map(PathBuf::from).collect(),
        ));
    }
    if clipboard.has(ContentFormat::Image)
        && let Some(png) = clipboard
            .get_image()
            .ok()
            .filter(|image| !image.is_empty())
            .and_then(|image| image.to_png().ok())
            .map(|png| png.get_bytes().to_vec())
            .filter(|png| !png.is_empty())
    {
        contents.push(ClipContent::Image(png));
    }
    contents
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
