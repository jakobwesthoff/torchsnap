// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One conversion of the `CLIPBOARD` selection, `INCR` included.
//!
//! Ported from clipboard-rs 1.0, pull request #93 at revision 480970bc,
//! `src/x11.rs` (`receive` and `convert`; 桃树夭, MIT, see
//! `THIRD-PARTY-NOTICES`), and changed for Torchsnap: the conversion is
//! stamped with the time the caller gives instead of `CurrentTime`; any
//! property type is accepted for content (Mousepad and Firefox answer
//! with types clipboard-rs rejected), `ATOM` is required for `TARGETS`
//! only; the waits go through `wait.rs` and a `ReadBudget` whose idle
//! wait each `INCR` chunk restarts; an owner change during the wait ends
//! the read and is kept for the watch.

use crate::linux::limits::{ReadBudget, ReadFailure, ReadLimits};
use crate::linux::x11::atoms::ProtocolAtoms;
use crate::linux::x11::wait::{Wake, Woken, wait};
use std::time::Instant;
use x11rb::connection::Connection;
use x11rb::errors::{ConnectionError, ReplyError, ReplyOrIdError};
use x11rb::protocol::Event;
use x11rb::protocol::xfixes;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, Property, Timestamp, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// The newest owner change that arrived while a read waited.
pub(crate) type PendingChange = Option<xfixes::SelectionNotifyEvent>;

/// What every conversion of one capture shares.
pub(crate) struct Conversion<'a> {
    pub(crate) connection: &'a RustConnection,
    pub(crate) atoms: &'a ProtocolAtoms,
    pub(crate) root: Window,
    pub(crate) wake: &'a Wake,
    /// The time the conversions are stamped with: the owner change's
    /// `selection_timestamp`, so an owner that refuses requests older
    /// than its claim answers them.
    pub(crate) time: Timestamp,
    /// When every read must end, whatever its limits allow: the quit
    /// of a hand-off. The watch has none.
    pub(crate) deadline: Option<Instant>,
}

impl Conversion<'_> {
    /// The owner's answer for `target`. Each read runs on a fresh
    /// requestor window, destroyed afterwards, so a late answer or `INCR`
    /// chunk of an abandoned read lands on a window that is gone instead
    /// of in the next read's property.
    ///
    /// An owner change that is pending already, or that arrives during the
    /// wait, ends the read with `Superseded` and stays in `pending`. A
    /// wake ends it with `Stopped`.
    pub(crate) fn read(
        &self,
        target: Atom,
        limits: &ReadLimits,
        pending: &mut PendingChange,
    ) -> Result<Vec<u8>, ReadFailure> {
        if pending.is_some() {
            return Err(ReadFailure::Superseded);
        }
        let limits = match self.deadline {
            Some(deadline) => limits.capped_at(deadline, Instant::now()),
            None => *limits,
        };
        let window = self.requestor_window().map_err(read_failure)?;
        let answer = self.transfer(window, target, &limits, pending);
        match self.connection.destroy_window(window) {
            Ok(cookie) => cookie.ignore_error(),
            Err(error) => log::debug!("destroy a requestor window: {error}"),
        }
        answer
    }

    /// An unmapped input-only window that hears its own property changes,
    /// which carry the `INCR` chunks.
    fn requestor_window(&self) -> Result<Window, ReplyOrIdError> {
        let window = self.connection.generate_id()?;
        self.connection.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            self.root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        Ok(window)
    }

    fn transfer(
        &self,
        window: Window,
        target: Atom,
        limits: &ReadLimits,
        pending: &mut PendingChange,
    ) -> Result<Vec<u8>, ReadFailure> {
        let property = self.atoms.TORCHSNAP_SELECTION;
        self.connection
            .convert_selection(window, self.atoms.CLIPBOARD, target, property, self.time)
            .map_err(ReadFailure::XConnection)?;
        let mut budget = ReadBudget::start(limits, Instant::now());
        let mut incr = false;
        let mut data = Vec::new();
        loop {
            let deadline = Instant::now() + budget.next_wait(Instant::now())?;
            let event = match wait(self.connection, self.wake, Some(deadline)) {
                Ok(Woken::Event(event)) => event,
                Ok(Woken::Wake) => return Err(ReadFailure::Stopped),
                // `next_wait` decides whether the read timed out.
                Ok(Woken::TimedOut) => continue,
                Err(error) => return Err(ReadFailure::XConnection(error)),
            };
            match event {
                Event::XfixesSelectionNotify(change) => {
                    *pending = Some(change);
                    return Err(ReadFailure::Superseded);
                }
                Event::SelectionNotify(notify)
                    if notify.requestor == window
                        && notify.selection == self.atoms.CLIPBOARD
                        && notify.target == target =>
                {
                    if notify.property == x11rb::NONE {
                        return Err(ReadFailure::Refused);
                    }
                }
                Event::PropertyNotify(change)
                    if incr
                        && change.window == window
                        && change.atom == property
                        && change.state == Property::NEW_VALUE => {}
                // Everything else belongs to no read of this window.
                _ => continue,
            }

            // The answer, or the next `INCR` chunk, read with delete: the
            // delete of the `INCR` property starts the transfer, the delete
            // of a chunk asks for the next one.
            let units =
                u32::try_from(budget.remaining_bytes().div_ceil(4).max(1)).unwrap_or(u32::MAX);
            let reply = self
                .connection
                .get_property(true, window, property, AtomEnum::ANY, 0, units)
                .map_err(ReadFailure::XConnection)?
                .reply()
                .map_err(reply_failure)?;
            if !incr && reply.type_ == self.atoms.INCR {
                // The value is a lower bound of the size to come.
                let announced = reply.value32().and_then(|mut size| size.next());
                if announced.is_some_and(|size| {
                    usize::try_from(size).unwrap_or(usize::MAX) > limits.max_bytes
                }) {
                    return Err(ReadFailure::TooLarge {
                        limit: limits.max_bytes,
                    });
                }
                // The announcement is the owner's first answer, after what
                // may have been a long encode: the first chunk gets a full
                // idle wait.
                budget.on_chunk(0, Instant::now())?;
                incr = true;
                continue;
            }
            if reply.bytes_after != 0 {
                return Err(ReadFailure::TooLarge {
                    limit: limits.max_bytes,
                });
            }
            // The type of a `TARGETS` answer is not checked: the atoms
            // need 32-bit values, and an atom the capture does not know
            // is dropped there.
            if target == self.atoms.TARGETS && reply.format != 32 {
                return Err(ReadFailure::Refused);
            }
            if incr && reply.value.is_empty() {
                return Ok(data);
            }
            budget.on_chunk(reply.value.len(), Instant::now())?;
            data.extend_from_slice(&reply.value);
            if !incr {
                return Ok(data);
            }
        }
    }
}

/// An X error answers a request about a window or an owner that is gone:
/// the read is refused. A broken connection ends the capture.
fn reply_failure(error: ReplyError) -> ReadFailure {
    match error {
        ReplyError::ConnectionError(error) => ReadFailure::XConnection(error),
        ReplyError::X11Error(error) => {
            log::debug!("the X server refused a clipboard read: {error:?}");
            ReadFailure::Refused
        }
    }
}

fn read_failure(error: ReplyOrIdError) -> ReadFailure {
    match error {
        ReplyOrIdError::ConnectionError(error) => ReadFailure::XConnection(error),
        ReplyOrIdError::X11Error(error) => reply_failure(ReplyError::X11Error(error)),
        // x11rb asks the server for fresh ids before they run out, so
        // this means the connection no longer works.
        ReplyOrIdError::IdsExhausted => ReadFailure::XConnection(ConnectionError::UnknownError),
    }
}
