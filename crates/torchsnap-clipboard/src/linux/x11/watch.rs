// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The watch thread: XFixes owner changes, a capture per change, the
//! delivery, and the reconnect after the X server went away.

use crate::delivery::Delivery;
use crate::linux::limits::ReadLimits;
use crate::linux::x11::atoms::{ProtocolAtoms, TypeAtoms};
use crate::linux::x11::capture::{CaptureEnd, capture_change};
use crate::linux::x11::reader::{Conversion, PendingChange};
use crate::linux::x11::wait::{Wake, Woken, wait, wake_pair};
use crate::watch_handle::WatchHandle;
use crate::{ClipboardError, OnChange};
use std::sync::Arc;
use std::time::Duration;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::{ConnectionError, ReplyOrIdError};
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{self, ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, Window, WindowClass};
use x11rb::rust_connection::RustConnection;

/// The waits between reconnect attempts. Xwayland starts again on the
/// next connect in about 145 ms.
const RECONNECT_DELAYS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// Connects on the caller's thread, so a failure reaches the caller, then
/// watches on a thread of its own.
pub(crate) fn start(
    content_limits: ReadLimits,
    on_change: OnChange,
) -> Result<WatchHandle, ClipboardError> {
    let session = WatchSession::connect()?;
    // A socket pair fails only when the process is out of descriptors.
    let (wake, waker) = wake_pair().map_err(ClipboardError::ThreadStart)?;
    let delivery = Arc::new(Delivery::new(on_change));
    let thread_delivery = Arc::clone(&delivery);
    std::thread::Builder::new()
        .name("clipboard-x11-watch".to_owned())
        .spawn(move || watch_loop(session, &wake, &thread_delivery, &content_limits))
        .map_err(ClipboardError::ThreadStart)?;
    Ok(WatchHandle::new(move || {
        waker.wake();
        delivery.stop();
    }))
}

fn watch_loop(
    mut session: WatchSession,
    wake: &Wake,
    delivery: &Delivery,
    content_limits: &ReadLimits,
) {
    let mut sequence: u64 = 0;
    loop {
        let error = match session.run(wake, delivery, &mut sequence, content_limits) {
            Ended::Stopped => return,
            Ended::Broken(error) => error,
        };
        log::warn!(reason:% = error; "Lost the X connection of the clipboard watch: {error}. Connecting again.");
        match reconnect(wake) {
            Some(connected) => session = connected,
            None => return,
        }
    }
}

/// Connects again after the delays of [`RECONNECT_DELAYS`]; a stop ends
/// the wait at once. `None` when stopped or when every attempt failed:
/// the watch then ends, and the callback is not called again.
fn reconnect(wake: &Wake) -> Option<WatchSession> {
    for delay in RECONNECT_DELAYS {
        match wake.woken_within(delay) {
            Ok(true) => return None,
            Ok(false) => {}
            Err(error) => {
                log::error!(reason:% = error; "Could not wait to reconnect the clipboard watch: {error}. The watch ended.");
                return None;
            }
        }
        match WatchSession::connect() {
            Ok(session) => {
                log::warn!("Connected the clipboard watch again; changes in the gap are lost");
                return Some(session);
            }
            Err(error) => {
                log::warn!(reason:% = error; "Could not reconnect the clipboard watch: {error}")
            }
        }
    }
    log::error!("Could not reconnect the clipboard watch to the X server. The watch ended.");
    None
}

enum Ended {
    Stopped,
    Broken(ConnectionError),
}

/// One connection of the watch and what was set up on it.
struct WatchSession {
    connection: RustConnection,
    atoms: ProtocolAtoms,
    types: TypeAtoms,
    root: Window,
}

impl WatchSession {
    fn connect() -> Result<Self, ClipboardError> {
        let (connection, screen) = x11rb::connect(None).map_err(ClipboardError::X11Connect)?;
        let has_xfixes = connection
            .extension_information(xfixes::X11_EXTENSION_NAME)
            .map_err(|error| ClipboardError::X11(error.into()))?
            .is_some();
        if !has_xfixes {
            return Err(ClipboardError::XFixesMissing);
        }
        Self::set_up(connection, screen).map_err(ClipboardError::X11)
    }

    /// Interns the atoms and asks XFixes for every change of the
    /// `CLIPBOARD` owner, reported to a window of the watch's own.
    fn set_up(connection: RustConnection, screen: usize) -> Result<Self, ReplyOrIdError> {
        connection.xfixes_query_version(5, 0)?.reply()?;
        let atoms = ProtocolAtoms::new(&connection)?.reply()?;
        let types = TypeAtoms::intern(&connection)?;
        let root = connection.setup().roots[screen].root;
        let window = connection.generate_id()?;
        connection
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )?
            .check()?;
        connection
            .xfixes_select_selection_input(
                window,
                atoms.CLIPBOARD,
                SelectionEventMask::SET_SELECTION_OWNER
                    | SelectionEventMask::SELECTION_WINDOW_DESTROY
                    | SelectionEventMask::SELECTION_CLIENT_CLOSE,
            )?
            .check()?;
        Ok(WatchSession {
            connection,
            atoms,
            types,
            root,
        })
    }

    /// Captures each owner change until a stop or a broken connection.
    /// Only the newest change waits in `pending`; one that arrives during
    /// a capture ends that capture and is read next. XFixes reports owner
    /// changes only, so the clipboard as it was when the watch started is
    /// not reported.
    fn run(
        &self,
        wake: &Wake,
        delivery: &Delivery,
        sequence: &mut u64,
        content_limits: &ReadLimits,
    ) -> Ended {
        let mut pending: PendingChange = None;
        loop {
            if let Some(change) = pending.take() {
                // The owner is gone, or cleared the selection.
                if change.owner == x11rb::NONE {
                    log::debug!("Passed over a clipboard change: the clipboard has no owner");
                    continue;
                }
                *sequence += 1;
                let conversion = Conversion {
                    connection: &self.connection,
                    atoms: &self.atoms,
                    root: self.root,
                    wake,
                    time: change.selection_timestamp,
                };
                let captured =
                    capture_change(&conversion, &self.types, &mut pending, content_limits);
                match captured {
                    Ok(Some(captured)) => delivery.deliver(*sequence, captured),
                    Ok(None) => {}
                    Err(CaptureEnd::Superseded) => {
                        log::debug!(change = *sequence; "Passed over clipboard change {sequence}: it was replaced while it was read");
                    }
                    Err(CaptureEnd::Stopped) => return Ended::Stopped,
                    Err(CaptureEnd::Broken(error)) => return Ended::Broken(error),
                }
                continue;
            }
            match wait(&self.connection, wake, None) {
                Ok(Woken::Event(Event::XfixesSelectionNotify(change))) => pending = Some(change),
                Ok(Woken::Event(_) | Woken::TimedOut) => {}
                Ok(Woken::Wake) => return Ended::Stopped,
                Err(error) => return Ended::Broken(error),
            }
        }
    }
}
