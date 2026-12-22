// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The X11 clipboard: XFixes for the owner changes, conversions of the
//! `CLIPBOARD` selection for the content, and an owner thread that holds
//! what Torchsnap writes.
//!
//! Each thread owns its connection and nothing shares one, so no thread
//! reads another's events. The X server sends a connection its events and
//! replies in the order it produces them, so a new owner's change arrives
//! before that owner's answer to a conversion; the capture relies on it.

mod atoms;
mod capture;
mod owner;
mod protocol;
mod reader;
mod wait;
mod watch;

use crate::linux::formats::{Route, write_items};
use crate::marks::OWN_WRITE_TYPE;
use crate::watch_handle::WatchHandle;
use crate::{ClipFormat, ClipboardError, OnChange};
use owner::{Command, Offer, OwnerThread};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a write waits for the owner thread to claim the clipboard.
/// The claim needs two round trips to the X server.
const CLAIM_TIMEOUT: Duration = Duration::from_secs(1);

/// The `CLIPBOARD` selection of the X server the environment names, also
/// Xwayland's on a Wayland desktop.
pub struct X11Clipboard {
    /// Started by the first write, and again by the write after it ended.
    /// The lock is held for each whole write, so one command is in
    /// flight.
    owner: Mutex<Option<OwnerThread>>,
}

impl X11Clipboard {
    /// No connection yet: the watch connects on `watch`, the owner on the
    /// first `write` or `write_text`.
    pub fn new() -> Self {
        X11Clipboard {
            owner: Mutex::new(None),
        }
    }

    /// Connects, checks for XFixes, and calls `on_change` for every
    /// owner change after this call; the clipboard as it is now is not
    /// reported. When the connection breaks (an Xwayland crash) the
    /// watch connects again and logs the gap.
    pub fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
        watch::start(on_change)
    }

    /// Puts `text` on the clipboard without the own-write marker, so the
    /// history records it.
    pub fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        self.claim(offer(write_items(
            Route::X11,
            vec![(ClipFormat::Text, text.as_bytes().to_vec())],
        )))
    }

    /// Puts these formats on the clipboard with the own-write marker, so
    /// the history does not record its own paste. Torchsnap serves the
    /// content until another client takes the clipboard or the
    /// `X11Clipboard` is dropped.
    pub fn write(&self, items: Vec<(ClipFormat, Vec<u8>)>) -> Result<(), ClipboardError> {
        if items.is_empty() {
            return Err(ClipboardError::NothingToWrite);
        }
        let mut offered = write_items(Route::X11, items);
        offered.push((OWN_WRITE_TYPE.to_owned(), Vec::new()));
        self.claim(offer(offered))
    }

    fn claim(&self, offer: Offer) -> Result<(), ClipboardError> {
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        if !owner.as_ref().is_some_and(OwnerThread::is_alive) {
            // Dropping an ended owner joins its thread.
            *owner = None;
            *owner = Some(OwnerThread::start()?);
        }
        owner
            .as_ref()
            .expect("an owner was started above when none was alive")
            .send(Command::Claim { offer }, Instant::now() + CLAIM_TIMEOUT)
    }
}

impl Default for X11Clipboard {
    fn default() -> Self {
        X11Clipboard::new()
    }
}

impl std::fmt::Debug for X11Clipboard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("X11Clipboard")
            .finish_non_exhaustive()
    }
}

fn offer(offered: Vec<(String, Vec<u8>)>) -> Offer {
    offered
        .into_iter()
        .map(|(name, bytes)| (name, Arc::from(bytes)))
        .collect()
}
