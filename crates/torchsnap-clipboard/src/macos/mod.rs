// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The macOS pasteboard: clipboard-rs reads and writes the formats,
//! `NSPasteboard` gives the marks and the `changeCount` the watch polls.

mod marks;

use crate::delivery::Delivery;
use crate::marks::{OWN_WRITE_TYPE, reads_content};
use crate::watch_handle::WatchHandle;
use crate::{ClipFormat, ClipboardChange, ClipboardError, OnChange};
use clipboard_rs::common::RustImage;
use clipboard_rs::{Clipboard, ClipboardContent, ClipboardContext, ContentFormat, RustImageData};
use objc2_app_kit::NSPasteboard;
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

    /// Calls `on_change` for every pasteboard change after this call; the
    /// pasteboard as it is now is not reported.
    pub fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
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
        Ok(WatchHandle::new(delivery, Box::new(move || stop.stop())))
    }

    /// Puts `text` on the pasteboard without the own-write marker, so the
    /// history records it.
    pub fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        context()?
            .set_text(text.to_owned())
            .map_err(ClipboardError::Pasteboard)
    }

    /// Puts these formats on the pasteboard with the own-write marker, so
    /// the history does not record its own paste. A format whose bytes do
    /// not decode is left out; clipboard-rs leaves out files that no
    /// longer exist.
    pub fn write(&self, items: Vec<(ClipFormat, Vec<u8>)>) -> Result<(), ClipboardError> {
        if items.is_empty() {
            return Err(ClipboardError::NothingToWrite);
        }
        let mut contents: Vec<ClipboardContent> = items
            .into_iter()
            .filter_map(|(format, bytes)| content_of(format, bytes))
            .collect();
        contents.push(ClipboardContent::Other(
            OWN_WRITE_TYPE.to_owned(),
            Vec::new(),
        ));
        context()?.set(contents).map_err(ClipboardError::Pasteboard)
    }
}

/// A context per call: it holds the general pasteboard and nothing else.
fn context() -> Result<ClipboardContext, ClipboardError> {
    ClipboardContext::new().map_err(ClipboardError::Pasteboard)
}

fn content_of(format: ClipFormat, bytes: Vec<u8>) -> Option<ClipboardContent> {
    let content = match format {
        ClipFormat::Text => String::from_utf8(bytes).ok().map(ClipboardContent::Text),
        ClipFormat::Html => String::from_utf8(bytes).ok().map(ClipboardContent::Html),
        ClipFormat::Rtf => String::from_utf8(bytes).ok().map(ClipboardContent::Rtf),
        ClipFormat::Files => serde_json::from_slice::<Vec<String>>(&bytes)
            .ok()
            .map(ClipboardContent::Files),
        ClipFormat::Image => RustImageData::from_bytes(&bytes)
            .ok()
            .map(ClipboardContent::Image),
    };
    if content.is_none() {
        log::warn!("{format:?} of a write does not decode; it is left out");
    }
    content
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
            let formats = if reads_content(&origin) {
                read_formats()
            } else {
                Vec::new()
            };
            if change_count() != count {
                return;
            }
            last_count = count;
            // `clearContents`, as a password manager does after its
            // timeout, raises the count and leaves nothing to read.
            if reads_content(&origin) && formats.is_empty() {
                log::debug!("no format of the pasteboard change could be read");
                return;
            }
            sequence += 1;
            delivery.deliver(sequence, ClipboardChange { formats, origin });
        });
    }
}

fn change_count() -> isize {
    NSPasteboard::generalPasteboard().changeCount()
}

/// The formats the history keeps, read as the gadget read them before
/// this crate: clipboard-rs's PNG conversion keeps the bytes, and so the
/// hashes, of existing entries. An empty value counts as missing.
fn read_formats() -> Vec<(ClipFormat, Vec<u8>)> {
    let clipboard = match context() {
        Ok(clipboard) => clipboard,
        Err(error) => {
            log::warn!("open the pasteboard: {error}");
            return Vec::new();
        }
    };
    let mut formats = Vec::new();
    let mut keep = |format: ClipFormat, read: Option<Vec<u8>>| {
        if let Some(bytes) = read.filter(|bytes| !bytes.is_empty()) {
            formats.push((format, bytes));
        }
    };
    if clipboard.has(ContentFormat::Text) {
        keep(
            ClipFormat::Text,
            clipboard.get_text().ok().map(String::into_bytes),
        );
    }
    if clipboard.has(ContentFormat::Html) {
        keep(
            ClipFormat::Html,
            clipboard.get_html().ok().map(String::into_bytes),
        );
    }
    if clipboard.has(ContentFormat::Rtf) {
        keep(
            ClipFormat::Rtf,
            clipboard.get_rich_text().ok().map(String::into_bytes),
        );
    }
    if clipboard.has(ContentFormat::Files) {
        let files = clipboard.get_files().ok().filter(|files| !files.is_empty());
        keep(
            ClipFormat::Files,
            files.and_then(|files| serde_json::to_vec(&files).ok()),
        );
    }
    if clipboard.has(ContentFormat::Image) {
        let image = clipboard.get_image().ok().filter(|image| !image.is_empty());
        keep(
            ClipFormat::Image,
            image
                .and_then(|image| image.to_png().ok())
                .map(|png| png.get_bytes().to_vec()),
        );
    }
    formats
}
