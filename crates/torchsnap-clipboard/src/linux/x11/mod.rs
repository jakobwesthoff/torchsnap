// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The X11 clipboard: XFixes for the owner changes, conversions of the
//! `CLIPBOARD` selection for the content, and an owner thread that holds
//! what Torchsnap writes and hands it to the clipboard manager at quit.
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
use crate::linux::limits::content_read_limits;
use crate::watch_handle::WatchHandle;
use crate::{ClipContent, Clipboard, ClipboardError, OnChange, WriteMarks};
use atoms::ProtocolAtoms;
use owner::{Command, Offer, OwnerThread};
use protocol::{HandOffStep, hand_off_step};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::xproto::{ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

/// How long a write waits for the owner thread to claim the clipboard.
const CLAIM_TIMEOUT: Duration = Duration::from_secs(1);

/// Which X server an [`X11Clipboard`] talks to. It decides how long the
/// read of a content may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XServer {
    /// The display server of an X11 session.
    Native,
    /// The X server a Wayland compositor runs for X clients.
    Xwayland,
}

/// The `CLIPBOARD` selection of the X server the environment names, also
/// Xwayland's on a Wayland desktop.
pub struct X11Clipboard {
    server: XServer,
    /// Started by the first write, and again by the write after it ended.
    /// The lock is held for each whole write, so one command is in
    /// flight.
    owner: Mutex<Option<OwnerThread>>,
}

impl X11Clipboard {
    /// No connection yet: the watch connects on `watch`, the owner on the
    /// first `write`.
    pub fn new(server: XServer) -> Self {
        X11Clipboard {
            server,
            owner: Mutex::new(None),
        }
    }

    fn claim(&self, offer: Offer) -> Result<(), ClipboardError> {
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        let thread = running_owner(&mut owner)?;
        // The timeout starts after the connect: a cold Xwayland start took
        // up to 434 ms in the VM runs.
        thread.send(Command::Claim { offer }, Instant::now() + CLAIM_TIMEOUT)
    }
}

impl Clipboard for X11Clipboard {
    /// Connects, checks for XFixes, and calls `on_change` for every
    /// owner change after this call; the clipboard as it is now is not
    /// reported. When the connection breaks (an Xwayland crash) the
    /// watch connects again and logs the gap.
    fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
        watch::start(content_read_limits(self.server), on_change)
    }

    /// Torchsnap serves the content until another client takes the
    /// clipboard or the `X11Clipboard` is dropped.
    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> Result<(), ClipboardError> {
        if contents.is_empty() {
            return Err(ClipboardError::NothingToWrite);
        }
        self.claim(offer(write_items(Route::X11, contents, marks)?))
    }

    /// Hands what the owner thread holds to the clipboard manager before
    /// the process quits, all within `limit`. Without a manager, or when
    /// the clipboard is not the owner thread's, nothing happens. A
    /// failure is logged: the quit goes on regardless.
    fn hand_off(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        let owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        // Without a live owner thread there is nothing to hand off, and a
        // connection would start Xwayland for it.
        let Some(thread) = owner.as_ref().filter(|owner| owner.is_alive()) else {
            return;
        };
        let step = match look_at_owners(thread.window()) {
            Ok(step) => step,
            Err(error) => {
                log::warn!(reason:% = error; "Could not look for the clipboard manager: {error}");
                return;
            }
        };
        match step {
            HandOffStep::HandOff => {}
            HandOffStep::NoManager => {
                log::debug!("Skipped the hand-off of the clipboard: no clipboard manager runs");
                return;
            }
            HandOffStep::NotOurs => {
                log::debug!("Skipped the hand-off of the clipboard: it is not Torchsnap's");
                return;
            }
        }
        match thread.send(Command::HandOff, deadline) {
            Ok(()) => log::debug!("Ended the hand-off to the clipboard manager"),
            Err(error) => {
                log::warn!(reason:% = error; "Could not hand the clipboard to the clipboard manager: {error}")
            }
        }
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

/// The owner thread, started when none is alive. The caller holds the
/// lock of `X11Clipboard::owner`.
fn running_owner(owner: &mut Option<OwnerThread>) -> Result<&OwnerThread, ClipboardError> {
    // `filter` drops an ended owner, which joins its thread, before the
    // new one starts. A failed start leaves `None`.
    let thread = match owner.take().filter(OwnerThread::is_alive) {
        Some(thread) => thread,
        None => OwnerThread::start()?,
    };
    Ok(owner.insert(thread))
}

// =========================================================================
// The hand-off at quit
// =========================================================================

/// What the owners of `CLIPBOARD` and `CLIPBOARD_MANAGER` leave to do, on
/// a connection of its own that closes on return.
fn look_at_owners(own_window: Window) -> Result<HandOffStep, ClipboardError> {
    let (connection, _) = x11rb::connect(None).map_err(ClipboardError::X11Connect)?;
    find_hand_off_step(&connection, own_window).map_err(ClipboardError::X11)
}

fn find_hand_off_step(
    connection: &RustConnection,
    own_window: Window,
) -> Result<HandOffStep, ReplyOrIdError> {
    let atoms = ProtocolAtoms::new(connection)?.reply()?;
    let clipboard_owner = connection
        .get_selection_owner(atoms.CLIPBOARD)?
        .reply()?
        .owner;
    let manager = connection
        .get_selection_owner(atoms.CLIPBOARD_MANAGER)?
        .reply()?
        .owner;
    Ok(hand_off_step(manager, clipboard_owner, own_window))
}
