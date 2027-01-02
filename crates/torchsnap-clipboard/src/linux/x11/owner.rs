// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `CLIPBOARD` owner: claims the selection and serves its requests,
//! with `INCR` also inside `MULTIPLE`, and the `SAVE_TARGETS` hand-off.
//!
//! Ported from rclipboard 0.0.1 `src/platform/x11.rs` (GitHub, Inc.,
//! MIT, see `THIRD-PARTY-NOTICES`) and changed for Torchsnap: commands
//! come through a queue and the wake socket and results go back through
//! a condvar, as `clippy.toml` bans the blocking channel receives; every
//! wait goes through `wait.rs`; the thread marks itself not alive when it
//! ends, so the next write starts a new one; a running `INCR` transfer
//! keeps its bytes after the selection is lost; the pure rules live in
//! `protocol.rs`.

use crate::ClipboardError;
use crate::linux::limits::READ_IDLE_TIMEOUT;
use crate::linux::x11::atoms::ProtocolAtoms;
use crate::linux::x11::protocol::{
    MetaTargets, chunk_at, incr_threshold, is_current, multiple_answers, save_targets_property,
    targets_answer,
};
use crate::linux::x11::wait::{Wake, Waker, Woken, wait, wake_pair};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::{ConnectionError, ReplyError, ReplyOrIdError};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    PropMode, Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent,
    Timestamp, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// The types and bytes of one claim, by type name: the owner thread
/// interns them on its own connection.
pub(crate) type Offer = Vec<(String, Arc<[u8]>)>;

pub(crate) enum Command {
    Claim { offer: Offer },
    HandOff,
    Stop,
}

// =========================================================================
// The caller's side
// =========================================================================

/// The owner thread as its callers see it. Dropping it stops the thread
/// and joins it.
pub(crate) struct OwnerThread {
    /// The window that owns the selection, as other clients see it.
    window: Window,
    shared: Arc<OwnerShared>,
    waker: Waker,
    thread: Option<JoinHandle<()>>,
}

impl OwnerThread {
    /// Connects and sets up on the caller's thread, so a failure reaches
    /// the caller, then serves on a thread of its own.
    pub(crate) fn start() -> Result<Self, ClipboardError> {
        let (connection, screen) = x11rb::connect(None).map_err(ClipboardError::X11Connect)?;
        let owner = Owner::set_up(connection, screen).map_err(ClipboardError::X11)?;
        let window = owner.window;
        // A socket pair fails only when the process is out of descriptors.
        let (wake, waker) = wake_pair().map_err(ClipboardError::ThreadStart)?;
        let shared = Arc::new(OwnerShared::new());
        let thread_shared = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("clipboard-x11-owner".to_owned())
            .spawn(move || owner.run(&wake, &thread_shared))
            .map_err(ClipboardError::ThreadStart)?;
        Ok(OwnerThread {
            window,
            shared,
            waker,
            thread: Some(thread),
        })
    }

    pub(crate) fn window(&self) -> Window {
        self.window
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.shared.lock().alive
    }

    /// Queues `command` and waits until the thread reports its outcome,
    /// ends, or `deadline` passes.
    pub(crate) fn send(&self, command: Command, deadline: Instant) -> Result<(), ClipboardError> {
        {
            let mut state = self.shared.lock();
            state.outcome = None;
            state.commands.push_back(command);
        }
        self.waker.wake();
        self.shared.wait_for_outcome(deadline)
    }
}

impl Drop for OwnerThread {
    fn drop(&mut self) {
        self.shared.lock().commands.push_back(Command::Stop);
        self.waker.wake();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("Could not end the clipboard owner: its X11 thread panicked");
        }
    }
}

/// The state the owner thread shares with its callers. `X11Clipboard`
/// holds a lock of its own around each call, so one command is in flight
/// and an outcome belongs to the caller that waits for it.
pub(crate) struct OwnerShared {
    state: Mutex<OwnerState>,
    changed: Condvar,
}

pub(crate) struct OwnerState {
    pub(crate) commands: VecDeque<Command>,
    /// False once the thread ended, by `Stop` or a broken connection.
    pub(crate) alive: bool,
    pub(crate) outcome: Option<Result<(), ClipboardError>>,
}

impl OwnerShared {
    pub(crate) fn new() -> Self {
        OwnerShared {
            state: Mutex::new(OwnerState {
                commands: VecDeque::new(),
                alive: true,
                outcome: None,
            }),
            changed: Condvar::new(),
        }
    }

    /// The lock survives a panic of the other side: the state stays
    /// consistent at every point a panic could leave it.
    pub(crate) fn lock(&self) -> MutexGuard<'_, OwnerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every queued command, taken at once, so one wake serves them all.
    pub(crate) fn take_commands(&self) -> Vec<Command> {
        self.lock().commands.drain(..).collect()
    }

    pub(crate) fn report(&self, outcome: Result<(), ClipboardError>) {
        self.lock().outcome = Some(outcome);
        self.changed.notify_all();
    }

    pub(crate) fn mark_ended(&self) {
        self.lock().alive = false;
        self.changed.notify_all();
    }

    pub(crate) fn wait_for_outcome(&self, deadline: Instant) -> Result<(), ClipboardError> {
        let mut state = self.lock();
        loop {
            if let Some(outcome) = state.outcome.take() {
                return outcome;
            }
            if !state.alive {
                return Err(ClipboardError::X11OwnerEnded);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ClipboardError::X11OwnerTimedOut);
            }
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

// =========================================================================
// The owner thread
// =========================================================================

/// The content the owner serves, with the time it was claimed at.
struct Stored {
    targets: Vec<(Atom, Arc<[u8]>)>,
    time: Timestamp,
}

/// One `INCR` transfer to a requestor. It holds its own bytes, so it runs
/// to the end after the selection was lost.
struct Transfer {
    requestor: Window,
    property: Atom,
    target: Atom,
    data: Arc<[u8]>,
    offset: usize,
    deadline: Instant,
}

struct Owner {
    connection: RustConnection,
    window: Window,
    atoms: ProtocolAtoms,
    meta: MetaTargets,
    threshold: usize,
    stored: Option<Stored>,
    /// A claim that waits for a server time.
    pending_claim: Option<Vec<(Atom, Arc<[u8]>)>>,
    transfers: Vec<Transfer>,
    /// A `SAVE_TARGETS` request waits for the manager's answer.
    hand_off_waiting: bool,
}

impl Owner {
    /// Interns the atoms and creates the owner window. The window hears
    /// its own property changes: a change of `TORCHSNAP_SELECTION` gives
    /// a claim its server time.
    fn set_up(connection: RustConnection, screen: usize) -> Result<Self, ReplyOrIdError> {
        let atoms = ProtocolAtoms::new(&connection)?.reply()?;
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
                &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )?
            .check()?;
        let threshold = incr_threshold(connection.maximum_request_bytes());
        let meta = MetaTargets {
            targets: atoms.TARGETS,
            timestamp: atoms.TIMESTAMP,
            multiple: atoms.MULTIPLE,
            save_targets: atoms.SAVE_TARGETS,
        };
        Ok(Owner {
            connection,
            window,
            atoms,
            meta,
            threshold,
            stored: None,
            pending_claim: None,
            transfers: Vec::new(),
            hand_off_waiting: false,
        })
    }

    fn run(mut self, wake: &Wake, shared: &OwnerShared) {
        match self.serve(wake, shared) {
            Ok(()) => {}
            Err(error) => log::warn!(
                reason:% = error; "Lost the X connection of the clipboard owner: {error}. Its content is gone."
            ),
        }
        shared.mark_ended();
    }

    /// Serves until `Stop`. A wake is drained before the queue is taken,
    /// so a command queued after the take rings again.
    fn serve(&mut self, wake: &Wake, shared: &OwnerShared) -> Result<(), ConnectionError> {
        loop {
            for command in shared.take_commands() {
                match command {
                    Command::Claim { offer } => self.ask_claim_time(offer, shared)?,
                    Command::HandOff => self.start_hand_off(shared)?,
                    Command::Stop => return Ok(()),
                }
            }
            let now = Instant::now();
            self.transfers.retain(|transfer| {
                let running = transfer.deadline > now;
                if !running {
                    log::debug!(
                        target = transfer.target, window = transfer.requestor, sent = transfer.offset, bytes = transfer.data.len(); "Dropped a stalled INCR transfer of target {} to window {}: {} of {} bytes sent",
                        transfer.target,
                        transfer.requestor,
                        transfer.offset,
                        transfer.data.len()
                    );
                }
                running
            });
            let deadline = self
                .transfers
                .iter()
                .map(|transfer| transfer.deadline)
                .min();
            match wait(&self.connection, wake, deadline)? {
                Woken::Event(event) => self.event(event, shared)?,
                Woken::Wake => wake.drain().map_err(ConnectionError::IoError)?,
                Woken::TimedOut => {}
            }
        }
    }

    // ---------------------------------------------------------------------
    // Claim
    // ---------------------------------------------------------------------

    /// A claim needs a real server time, so a request from before it can
    /// be told apart: writing nothing to a property of the owner window
    /// makes the server send a `PropertyNotify` with its time. The write
    /// replaces: the hand-off and the clipboard manager leave an `ATOM`
    /// list there, and an append of another type would fail with
    /// `BadMatch` and no notify.
    fn ask_claim_time(
        &mut self,
        offer: Offer,
        shared: &OwnerShared,
    ) -> Result<(), ConnectionError> {
        let cookies = offer
            .iter()
            .map(|(name, _)| self.connection.intern_atom(false, name.as_bytes()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut targets = Vec::with_capacity(offer.len());
        for (cookie, (_, data)) in cookies.into_iter().zip(offer) {
            match checked(cookie.reply())? {
                Ok(reply) => targets.push((reply.atom, data)),
                Err(error) => {
                    shared.report(Err(ClipboardError::X11(error.into())));
                    return Ok(());
                }
            }
        }
        self.connection.change_property8(
            PropMode::REPLACE,
            self.window,
            self.atoms.TORCHSNAP_SELECTION,
            AtomEnum::STRING,
            &[],
        )?;
        self.pending_claim = Some(targets);
        Ok(())
    }

    fn claim(
        &mut self,
        time: Timestamp,
        targets: Vec<(Atom, Arc<[u8]>)>,
        shared: &OwnerShared,
    ) -> Result<(), ConnectionError> {
        self.connection
            .set_selection_owner(self.window, self.atoms.CLIPBOARD, time)?;
        self.stored = Some(Stored { targets, time });
        let owner = checked(
            self.connection
                .get_selection_owner(self.atoms.CLIPBOARD)?
                .reply(),
        )?;
        match owner {
            Ok(owner) if owner.owner == self.window => shared.report(Ok(())),
            // Another client claimed with a later time in between; its
            // content is the newer copy, and stays.
            Ok(_) => {
                log::warn!("Could not claim the clipboard: another X client took it meanwhile");
                self.stored = None;
                shared.report(Ok(()));
            }
            Err(error) => {
                self.stored = None;
                shared.report(Err(ClipboardError::X11(error.into())));
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------------
    // Hand-off
    // ---------------------------------------------------------------------

    /// Asks the clipboard manager to save the content (ICCCM
    /// `SAVE_TARGETS`): the targets to save go into a property of the
    /// owner window, and the manager's requests are served as usual until
    /// its `SelectionNotify` reports the end. Nothing stored, or a
    /// selection another client owns by now, is done at once.
    fn start_hand_off(&mut self, shared: &OwnerShared) -> Result<(), ConnectionError> {
        let Some(stored) = &self.stored else {
            log::debug!("Skipped the hand-off of the clipboard: its owner holds no content");
            shared.report(Ok(()));
            return Ok(());
        };
        let owner = checked(
            self.connection
                .get_selection_owner(self.atoms.CLIPBOARD)?
                .reply(),
        )?;
        if !owner.is_ok_and(|owner| owner.owner == self.window) {
            log::debug!("Skipped the hand-off of the clipboard: another client took it");
            shared.report(Ok(()));
            return Ok(());
        }
        let content_targets: Vec<Atom> = stored.targets.iter().map(|&(atom, _)| atom).collect();
        self.connection.change_property32(
            PropMode::REPLACE,
            self.window,
            self.atoms.TORCHSNAP_SELECTION,
            AtomEnum::ATOM,
            &save_targets_property(&self.meta, &content_targets),
        )?;
        self.connection.convert_selection(
            self.window,
            self.atoms.CLIPBOARD_MANAGER,
            self.atoms.SAVE_TARGETS,
            self.atoms.TORCHSNAP_SELECTION,
            stored.time,
        )?;
        self.hand_off_waiting = true;
        Ok(())
    }

    // ---------------------------------------------------------------------
    // Events
    // ---------------------------------------------------------------------

    fn event(&mut self, event: Event, shared: &OwnerShared) -> Result<(), ConnectionError> {
        match event {
            Event::SelectionRequest(request) => self.request(request)?,
            // A clear from before the claim belongs to an earlier one.
            Event::SelectionClear(clear)
                if clear.selection == self.atoms.CLIPBOARD
                    && self
                        .stored
                        .as_ref()
                        .is_some_and(|stored| is_current(clear.time, stored.time)) =>
            {
                self.stored = None;
            }
            Event::PropertyNotify(notify)
                if notify.window == self.window
                    && notify.atom == self.atoms.TORCHSNAP_SELECTION
                    && notify.state == Property::NEW_VALUE =>
            {
                if let Some(targets) = self.pending_claim.take() {
                    self.claim(notify.time, targets, shared)?;
                }
            }
            Event::PropertyNotify(notify) if notify.state == Property::DELETE => {
                self.next_chunk(notify.window, notify.atom)?;
            }
            Event::SelectionNotify(notify)
                if self.hand_off_waiting
                    && notify.requestor == self.window
                    && notify.selection == self.atoms.CLIPBOARD_MANAGER =>
            {
                self.hand_off_waiting = false;
                if notify.property == x11rb::NONE {
                    log::warn!(
                        "Could not have the clipboard saved: the clipboard manager did not save it"
                    );
                } else {
                    log::debug!("Handed the clipboard to the clipboard manager, which saved it");
                }
                shared.report(Ok(()));
            }
            // The requestor is gone; its transfers cannot finish.
            Event::Error(error) => self
                .transfers
                .retain(|transfer| transfer.requestor != error.bad_value),
            _ => {}
        }
        Ok(())
    }

    /// Answers one `SelectionRequest`. A request from before the claim,
    /// or one after the selection was lost, is refused.
    fn request(&mut self, request: SelectionRequestEvent) -> Result<(), ConnectionError> {
        // Old clients send no property and expect the target's name.
        let without_property = request.property == x11rb::NONE;
        let property = if without_property {
            request.target
        } else {
            request.property
        };
        let current = self
            .stored
            .as_ref()
            .is_some_and(|stored| is_current(request.time, stored.time));
        let converted = request.selection == self.atoms.CLIPBOARD
            && current
            // `MULTIPLE` names its pairs in the property, so it needs one.
            && !(without_property && request.target == self.atoms.MULTIPLE)
            && self.convert(request.requestor, request.target, property)?;
        self.connection.send_event(
            false,
            request.requestor,
            EventMask::NO_EVENT,
            SelectionNotifyEvent {
                response_type: SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: request.time,
                requestor: request.requestor,
                selection: request.selection,
                target: request.target,
                property: if converted { property } else { x11rb::NONE },
            },
        )?;
        Ok(())
    }

    /// Writes the answer for `target` to the requestor's `property`, or
    /// starts an `INCR` transfer there. `false` refuses it.
    fn convert(
        &mut self,
        requestor: Window,
        target: Atom,
        property: Atom,
    ) -> Result<bool, ConnectionError> {
        if target == self.atoms.MULTIPLE {
            return self.multiple(requestor, property);
        }
        self.convert_one(requestor, target, property)
    }

    fn convert_one(
        &mut self,
        requestor: Window,
        target: Atom,
        property: Atom,
    ) -> Result<bool, ConnectionError> {
        let Some(stored) = &self.stored else {
            return Ok(false);
        };
        if target == self.atoms.TARGETS {
            let content_targets: Vec<Atom> = stored.targets.iter().map(|&(atom, _)| atom).collect();
            self.connection.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::ATOM,
                &targets_answer(&self.meta, &content_targets),
            )?;
            return Ok(true);
        }
        if target == self.atoms.TIMESTAMP {
            self.connection.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::INTEGER,
                &[stored.time],
            )?;
            return Ok(true);
        }
        if target == self.atoms.SAVE_TARGETS {
            self.connection.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                self.atoms.NULL,
                &[],
            )?;
            return Ok(true);
        }
        let Some((_, data)) = stored.targets.iter().find(|(atom, _)| *atom == target) else {
            return Ok(false);
        };
        if data.len() <= self.threshold {
            self.connection.change_property8(
                PropMode::REPLACE,
                requestor,
                property,
                target,
                data,
            )?;
            return Ok(true);
        }

        // Too large for one request: announce the size as `INCR` and
        // send the chunks as the requestor deletes the property.
        let data = Arc::clone(data);
        self.connection.change_window_attributes(
            requestor,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        self.connection.change_property32(
            PropMode::REPLACE,
            requestor,
            property,
            self.atoms.INCR,
            &[u32::try_from(data.len()).unwrap_or(u32::MAX)],
        )?;
        self.transfers
            .retain(|transfer| transfer.requestor != requestor || transfer.property != property);
        self.transfers.push(Transfer {
            requestor,
            property,
            target,
            data,
            offset: 0,
            deadline: Instant::now() + READ_IDLE_TIMEOUT,
        });
        Ok(true)
    }

    /// Serves each pair of a `MULTIPLE` request, an `INCR` transfer per
    /// large pair included, and writes the list back with the refused
    /// pairs set to `None`.
    fn multiple(&mut self, requestor: Window, property: Atom) -> Result<bool, ConnectionError> {
        if self.stored.is_none() {
            return Ok(false);
        }
        // The list goes back in one request, so a longer one is refused.
        let units = u32::try_from(self.threshold / 4).unwrap_or(u32::MAX);
        let reply = checked(
            self.connection
                .get_property(false, requestor, property, AtomEnum::ANY, 0, units)?
                .reply(),
        )?;
        let Ok(reply) = reply else {
            return Ok(false);
        };
        if reply.bytes_after != 0 {
            return Ok(false);
        }
        let Some(pairs) = reply.value32() else {
            return Ok(false);
        };
        let pairs: Vec<Atom> = pairs.collect();
        let multiple = self.atoms.MULTIPLE;
        let mut broken = None;
        let answers = multiple_answers(multiple, &pairs, |target, pair_property| {
            match self.convert_one(requestor, target, pair_property) {
                Ok(served) => served,
                Err(error) => {
                    broken = Some(error);
                    false
                }
            }
        });
        if let Some(error) = broken {
            return Err(error);
        }
        let Some(answers) = answers else {
            return Ok(false);
        };
        self.connection.change_property32(
            PropMode::REPLACE,
            requestor,
            property,
            reply.type_,
            &answers,
        )?;
        Ok(true)
    }

    /// Sends the next `INCR` chunk once the requestor deleted the last
    /// one. The empty chunk at the end finishes the transfer.
    fn next_chunk(&mut self, window: Window, property: Atom) -> Result<(), ConnectionError> {
        let Some(index) = self
            .transfers
            .iter()
            .position(|transfer| transfer.requestor == window && transfer.property == property)
        else {
            return Ok(());
        };
        let transfer = &mut self.transfers[index];
        let chunk = chunk_at(transfer.offset, transfer.data.len(), self.threshold);
        let finished = chunk.is_empty();
        transfer.offset = chunk.end;
        transfer.deadline = Instant::now() + READ_IDLE_TIMEOUT;
        self.connection.change_property8(
            PropMode::APPEND,
            window,
            property,
            transfer.target,
            &transfer.data[chunk],
        )?;
        if finished {
            self.transfers.swap_remove(index);
        }
        Ok(())
    }
}

/// Splits a reply: a broken connection ends the thread, an X error is
/// the request's own.
fn checked<R>(result: Result<R, ReplyError>) -> Result<Result<R, ReplyError>, ConnectionError> {
    match result {
        Err(ReplyError::ConnectionError(error)) => Err(error),
        other => Ok(other),
    }
}

#[cfg(test)]
#[path = "owner_tests.rs"]
mod tests;
