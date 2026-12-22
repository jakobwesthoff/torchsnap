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
use crate::marks::OWN_WRITE_TYPE;
use crate::watch_handle::WatchHandle;
use crate::{ClipFormat, ClipboardError, OnChange};
use atoms::{ProtocolAtoms, TypeAtoms};
use capture::{CaptureEnd, capture_change};
use owner::{Command, Offer, OwnerThread};
use protocol::{HandOffStep, hand_off_step, pid_from};
use reader::Conversion;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use wait::wake_pair;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::res::{self, ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

/// How long a write waits for the owner thread to claim the clipboard.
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
    /// first `write` or `write_text`, or on a `hand_off` that takes the
    /// clipboard over from GPUI's window.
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

    /// Hands this process's clipboard content to the clipboard manager
    /// before the process quits, all within `limit`. Content that another
    /// window of this process holds, GPUI's, is taken over first, so the
    /// manager gets it too. Without a manager nothing happens. A failure
    /// is logged: the quit goes on regardless.
    pub fn hand_off(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        let own_window = owner
            .as_ref()
            .filter(|owner| owner.is_alive())
            .map(OwnerThread::window);
        match look_at_owners(own_window, deadline) {
            Ok(HandOffWork::Nothing) => return,
            Ok(HandOffWork::HandOff) => {}
            Ok(HandOffWork::TakeOver(offer)) => {
                let taken = running_owner(&mut owner)
                    .and_then(|thread| thread.send(Command::Claim { offer }, deadline));
                if let Err(error) = taken {
                    log::warn!("take the clipboard over from GPUI's window: {error}");
                    return;
                }
            }
            Err(error) => {
                log::warn!("look for the clipboard manager: {error}");
                return;
            }
        }
        let Some(thread) = owner.as_ref() else {
            return;
        };
        match thread.send(Command::HandOff, deadline) {
            Ok(()) => log::debug!("the hand-off to the clipboard manager ended"),
            Err(error) => log::warn!("hand the clipboard to the clipboard manager: {error}"),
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
// The takeover at quit
// =========================================================================

/// What the owners of `CLIPBOARD` and `CLIPBOARD_MANAGER` leave to do.
enum HandOffWork {
    Nothing,
    HandOff,
    /// GPUI's window holds the clipboard; this is its content, to claim.
    TakeOver(Offer),
}

/// Looks at the owners, and reads GPUI's content for a takeover, on a
/// connection of its own that only reads and closes on return.
fn look_at_owners(
    own_window: Option<Window>,
    deadline: Instant,
) -> Result<HandOffWork, ClipboardError> {
    let (connection, screen) = x11rb::connect(None).map_err(ClipboardError::X11Connect)?;
    find_hand_off_work(&connection, screen, own_window, deadline).map_err(ClipboardError::X11)
}

fn find_hand_off_work(
    connection: &RustConnection,
    screen: usize,
    own_window: Option<Window>,
    deadline: Instant,
) -> Result<HandOffWork, ReplyOrIdError> {
    let atoms = ProtocolAtoms::new(connection)?.reply()?;
    let clipboard_owner = connection
        .get_selection_owner(atoms.CLIPBOARD)?
        .reply()?
        .owner;
    let manager = connection
        .get_selection_owner(atoms.CLIPBOARD_MANAGER)?
        .reply()?
        .owner;
    let step = hand_off_step(
        manager,
        clipboard_owner,
        own_window,
        |window| client_pid(connection, window),
        std::process::id(),
    );
    match step {
        HandOffStep::NoManager => {
            log::debug!("no hand-off: no clipboard manager runs");
            return Ok(HandOffWork::Nothing);
        }
        HandOffStep::NotOurs => {
            log::debug!("no hand-off: the clipboard has no owner, or one outside this process");
            return Ok(HandOffWork::Nothing);
        }
        HandOffStep::HandOff => return Ok(HandOffWork::HandOff),
        HandOffStep::TakeOver => {}
    }

    // GPUI's window answers a conversion stamped `CurrentTime`. Nobody
    // rings this wake; the reads end at the deadline.
    let types = TypeAtoms::intern(connection)?;
    let (wake, _waker) =
        wake_pair().map_err(|error| ReplyOrIdError::ConnectionError(error.into()))?;
    let conversion = Conversion {
        connection,
        atoms: &atoms,
        root: connection.setup().roots[screen].root,
        wake: &wake,
        time: x11rb::CURRENT_TIME,
        deadline: Some(deadline),
    };
    let mut pending = None;
    match capture_change(&conversion, &types, &mut pending) {
        // The take-over is a user's copy, so it gets no marker.
        Ok(Some(change)) if !change.formats.is_empty() => Ok(HandOffWork::TakeOver(offer(
            write_items(Route::X11, change.formats),
        ))),
        Ok(_) => {
            log::debug!("GPUI's clipboard holds nothing to take over");
            Ok(HandOffWork::Nothing)
        }
        Err(CaptureEnd::Broken(error)) => Err(error.into()),
        Err(end) => {
            log::debug!("the takeover read ended early: {end:?}");
            Ok(HandOffWork::Nothing)
        }
    }
}

/// The process of the client that created `window`, through X-Resource.
/// `None` when the server lacks the extension or cannot tell, as the
/// takeover then cannot know the window is GPUI's.
fn client_pid(connection: &RustConnection, window: Window) -> Option<u32> {
    match connection.extension_information(res::X11_EXTENSION_NAME) {
        Ok(Some(_)) => {}
        Ok(None) => {
            log::debug!("the X server has no X-Resource extension, so no takeover");
            return None;
        }
        Err(error) => {
            log::debug!("ask the X server for X-Resource: {error}");
            return None;
        }
    }
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    let reply = match connection.res_query_client_ids(&[spec]) {
        Ok(cookie) => cookie.reply(),
        Err(error) => Err(error.into()),
    };
    match reply {
        Ok(reply) => pid_from(&reply.ids),
        Err(error) => {
            log::debug!("ask the X server for the clipboard owner's process: {error}");
            None
        }
    }
}
