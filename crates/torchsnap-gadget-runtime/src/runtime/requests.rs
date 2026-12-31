// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The request table
//
// A gadget starts HTTP requests, commands, website lookups and
// sleeps through the `requests` import and takes their outcomes
// later. The table is the only place that knows the ids. It runs
// the work on the host runtime, off every guest call and off the
// lane, holds each outcome until the gadget takes it, and tells
// the lane when one is ready.
//
// One table belongs to one instance. The id counter belongs to
// the slot and is shared by every table the slot creates, so an id
// is never minted twice while the process runs and a stale id of
// an earlier instance matches nothing in the new table.
// =========================================================

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::{Semaphore, oneshot, watch};

use crate::bindings::torchsnap::host::command::{CommandError, CommandResult};
use crate::bindings::torchsnap::host::dark_mode::DarkModeError;
use crate::bindings::torchsnap::host::http::{HttpError, HttpResponse};
use crate::bindings::torchsnap::host::launchables::{Launchable, LaunchablesError};
use crate::bindings::torchsnap::host::system_actions::SystemActionError;
use crate::bindings::torchsnap::host::website_metadata::{LookupResult, WebsiteMetadataError};

use super::clock::Clock;
use super::limits::GuestExport;
use torchsnap_gadget_services::host_api::views::SessionId;
use torchsnap_gadget_services::images::transform::Transformed;
use torchsnap_gadget_ui::images::ImageError;

pub(crate) type RequestId = u64;

/// The console thread of a request: every record about the request is in it,
/// whichever call writes the record.
pub(crate) fn request_thread(id: RequestId) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Request, id)
}

/// Who a request belongs to. Requests are looked up by id only: the
/// gadget is one trust domain, and its executor is shared by all owners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RequestOwner {
    Gadget,
    Session(SessionId),
}

/// How many HTTP requests, commands and website lookups run at once.
pub(crate) const MAX_RUNNING_NETWORK_REQUESTS: usize = 4;
/// How many of them wait for a slot to run.
pub(crate) const MAX_WAITING_NETWORK_REQUESTS: usize = 32;
/// How many sleeps the gadget scope, and each session, may have.
const MAX_SLEEPS: usize = 16;
/// How many transformations of pictures the gadget may have, running and
/// not yet taken.
const MAX_TRANSFORMS: usize = 8;
/// How many bytes of outcomes the gadget may leave untaken.
const MAX_HELD_BYTES: usize = 32 * 1024 * 1024;
/// The same for transformed pictures, which are larger than other outcomes
/// and would otherwise leave no room for them.
const MAX_HELD_PICTURE_BYTES: usize = 512 * 1024 * 1024;
pub(crate) use torchsnap_gadget_services::host_api::user_stamp::UserStamp as Stamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Http,
    Command,
    Metadata,
    Sleep,
    /// The user's answer in the system's file panel.
    Pick,
    /// An action of the computer, which the system may hold back until the
    /// user consents.
    SystemAction,
    /// A change of the dark mode, which the system may hold back the same
    /// way.
    DarkMode,
    /// A list of the applications or the settings panes.
    Launchables,
    /// A picture written in another format or size.
    Transform,
}

impl Kind {
    /// Whether the request runs against the shared limit of network
    /// requests. The others wait for a clock, a person or the system and
    /// use no network, so they neither take a permit nor count against the
    /// limit; each is bounded in its own way (`MAX_SLEEPS`, one panel per
    /// gadget, one running action of each kind, one dark mode change, one
    /// list of each kind of launchable).
    fn is_network(self) -> bool {
        !matches!(
            self,
            Self::Sleep
                | Self::Pick
                | Self::SystemAction
                | Self::DarkMode
                | Self::Launchables
                | Self::Transform
        )
    }

    /// Whether the completion carries the stamp of the call that started
    /// the request, so that what follows may show a message or dismiss the
    /// launcher.
    fn lends_stamp(self) -> bool {
        self.is_network() || matches!(self, Self::SystemAction | Self::DarkMode | Self::Transform)
    }
}

/// What a finished request holds until the gadget takes it.
#[derive(Debug)]
pub(crate) enum Outcome {
    Http(Result<HttpResponse, HttpError>),
    Command(Result<CommandResult, CommandError>),
    Metadata(Result<LookupResult, WebsiteMetadataError>),
    Slept,
    /// The file the user chose, opened, `None` when they cancelled.
    Pick(
        Result<
            Option<torchsnap_gadget_services::caps::PickedFile>,
            torchsnap_gadget_services::caps::PickCapError,
        >,
    ),
    SystemAction(Result<(), SystemActionError>),
    DarkMode(Result<(), DarkModeError>),
    Launchables(Result<Vec<Launchable>, LaunchablesError>),
    Transform(Result<Transformed, ImageError>),
}

/// How the table ends a request the gadget cancels.
pub(crate) enum Stop {
    /// Dropping the future ends the work.
    Drop,
    /// The work cleans up after itself when told to: the sender is fired
    /// and the future runs to its end. Dropping it while it runs would
    /// skip the clean-up.
    Kill(oneshot::Sender<()>),
    /// Nothing can end the work. The entry stays as a tombstone, holding
    /// its slot and its permit, until the work returns and its outcome is
    /// thrown away.
    RunsOn,
}

/// The future of a request, made once the table has minted the request's
/// id.
pub(crate) type Job =
    Box<dyn FnOnce(RequestId) -> Pin<Box<dyn Future<Output = Outcome> + Send>> + Send>;

pub(crate) struct Work {
    pub(crate) kind: Kind,
    pub(crate) future: Job,
    pub(crate) stop: Stop,
}

impl Work {
    /// Work that does not need to know its request's number.
    pub(crate) fn new(
        kind: Kind,
        future: impl Future<Output = Outcome> + Send + 'static,
        stop: Stop,
    ) -> Self {
        Self {
            kind,
            future: Box::new(move |_| Box::pin(future)),
            stop,
        }
    }

    /// Work that writes records of its own and puts them in the thread of
    /// its request, so it is built from the id the table mints. A start the
    /// table refuses never calls `build`.
    pub(crate) fn with_id<F>(
        kind: Kind,
        build: impl FnOnce(RequestId) -> F + Send + 'static,
        stop: Stop,
    ) -> Self
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        Self {
            kind,
            future: Box::new(move |id| Box::pin(build(id))),
            stop,
        }
    }
}

/// A request that finished, for the lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Completion {
    pub(crate) id: RequestId,
    pub(crate) owner: RequestOwner,
    /// The inherited stamp, if it was still alive.
    pub(crate) stamp: Option<Stamp>,
}

/// What a guest call may do with requests, by the export it runs in.
///
/// `enable`, `update` and `search` carry the gadget's own tasks, and a
/// view's `open` and `update` carry the session's, so they start, cancel
/// and take. A `stats` call reads, so it takes and cancels.
/// `describe` and `disable` run no task, but the SDK drops the gadget's
/// tasks in them, which cancels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RequestAccess {
    pub(crate) start: bool,
    pub(crate) take: bool,
    pub(crate) cancel: bool,
}

impl RequestAccess {
    pub(crate) const NONE: Self = Self {
        start: false,
        take: false,
        cancel: false,
    };

    pub(crate) fn of(export: GuestExport) -> Self {
        let all = Self {
            start: true,
            take: true,
            cancel: true,
        };
        match export {
            GuestExport::Enable
            | GuestExport::GadgetEventsUpdate
            | GuestExport::Search
            | GuestExport::UiOpen
            | GuestExport::UiUpdate => all,
            GuestExport::GadgetEventsStats => Self {
                start: false,
                take: true,
                cancel: true,
            },
            // A view's `describe` and `close` run no task, but a `close` drops
            // the session's, which cancels what they wait on.
            GuestExport::QueryDescribe
            | GuestExport::Disable
            | GuestExport::UiDescribe
            | GuestExport::UiClose => Self {
                start: false,
                take: false,
                cancel: true,
            },
        }
    }
}

pub(crate) struct RequestTable {
    shared: Arc<Shared>,
}

struct Shared {
    ids: Arc<AtomicU64>,
    clock: Arc<dyn Clock>,
    ready: Box<dyn Fn(Completion) + Send + Sync>,
    permits: Arc<Semaphore>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    entries: HashMap<RequestId, Entry>,
    /// Sessions that ended and may still have a call inside the guest.
    closed_owners: HashSet<SessionId>,
    held_bytes: usize,
    /// Counted apart from `held_bytes`, against a bound of its own.
    held_picture_bytes: usize,
    closed: bool,
}

struct Entry {
    kind: Kind,
    owner: RequestOwner,
    stamp: Option<Stamp>,
    stage: Stage,
    cancel: watch::Sender<bool>,
    stop: Option<Stop>,
}

enum Stage {
    /// Waiting for a network permit: no work has begun, so a cancel can
    /// still end the request outright.
    Queued,
    Running,
    Done {
        outcome: Outcome,
        bytes: usize,
        delivered: bool,
    },
    /// Cancelled while the work cannot be ended.
    Tombstone,
}

/// Why the table did not take another request. The text is what the gadget
/// reads in `start-error.busy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartRefusal {
    /// The gadget is being turned off.
    TurningOff,
    /// The view that would own the request is closed.
    ViewClosed,
    /// The owner already has the most sleeps it may have.
    TooManySleeps,
    /// The gadget already has the most network requests it may have.
    TooManyRequests,
    /// The gadget already has the most transformations it may have.
    TooManyTransforms,
}

impl std::fmt::Display for StartRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TurningOff => f.write_str("the gadget is being turned off"),
            Self::ViewClosed => f.write_str("the view is closed"),
            Self::TooManySleeps => write!(f, "too many sleeps: at most {MAX_SLEEPS} at once"),
            Self::TooManyTransforms => write!(
                f,
                "too many transformations: at most {MAX_TRANSFORMS} at once, taken ones aside"
            ),
            Self::TooManyRequests => write!(
                f,
                "too many requests: at most {MAX_RUNNING_NETWORK_REQUESTS} run and \
                 {MAX_WAITING_NETWORK_REQUESTS} wait"
            ),
        }
    }
}

impl RequestTable {
    pub(crate) fn new(
        ids: Arc<AtomicU64>,
        clock: Arc<dyn Clock>,
        ready: impl Fn(Completion) + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                ids,
                clock,
                ready: Box::new(ready),
                permits: Arc::new(Semaphore::new(MAX_RUNNING_NETWORK_REQUESTS)),
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Starts the work for `owner` and returns its id. The stamp is the one
    /// of the starting call, `None` for a call that has none.
    pub(crate) fn start(
        &self,
        work: Work,
        stamp: Option<Stamp>,
        owner: RequestOwner,
    ) -> Result<RequestId, StartRefusal> {
        let Work {
            kind,
            future: build,
            stop,
        } = work;
        let ends_by_drop = matches!(stop, Stop::Drop);
        let (cancel, cancelled) = watch::channel(false);

        let id = {
            let mut state = self.shared.lock();
            if state.closed {
                return Err(StartRefusal::TurningOff);
            }
            if let RequestOwner::Session(session) = owner
                && state.closed_owners.contains(&session)
            {
                return Err(StartRefusal::ViewClosed);
            }
            state.check_room_for(kind, owner)?;
            let id = self.shared.ids.fetch_add(1, Ordering::SeqCst) + 1;
            state.entries.insert(
                id,
                Entry {
                    kind,
                    owner,
                    stamp,
                    // A request without a permit runs from the start.
                    stage: if kind.is_network() {
                        Stage::Queued
                    } else {
                        Stage::Running
                    },
                    cancel,
                    stop: Some(stop),
                },
            );
            id
        };

        let future = build(id);
        torchsnap_base::runtime::spawn(run(
            Arc::clone(&self.shared),
            id,
            kind,
            future,
            ends_by_drop,
            cancelled,
        ));
        Ok(id)
    }

    /// Ends the request. Its outcome, finished or not, is dropped and no
    /// completion follows. An id this table does not know is ignored.
    pub(crate) fn cancel(&self, id: RequestId) {
        let mut state = self.shared.lock();
        state.cancel(id);
    }

    /// The session ended: every request it owns is cancelled as `cancel`
    /// does one, and a later start for it is refused, since a call of the
    /// session may still be inside the guest and start more.
    pub(crate) fn close_owner(&self, session: SessionId) {
        let owner = RequestOwner::Session(session);
        let mut state = self.shared.lock();
        state.closed_owners.insert(session);
        let ids: Vec<RequestId> = state
            .entries
            .iter()
            .filter(|(_, entry)| entry.owner == owner)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            state.cancel(id);
        }
    }

    /// No call of the session can run any more, so its closed mark is no
    /// longer needed. Session ids are never reused, so the mark cannot
    /// come back to bite a later session.
    pub(crate) fn forget_owner(&self, session: SessionId) {
        self.shared.lock().closed_owners.remove(&session);
    }

    /// How many sessions are marked closed.
    #[cfg(test)]
    pub(crate) fn closed_owners(&self) -> usize {
        self.shared.lock().closed_owners.len()
    }

    /// How many network permits no request holds.
    #[cfg(test)]
    pub(crate) fn free_permits(&self) -> usize {
        self.shared.permits.available_permits()
    }

    /// How many requests the table still holds.
    #[cfg(test)]
    pub(crate) fn open_requests(&self) -> usize {
        self.shared.lock().entries.len()
    }

    /// Ends every request and refuses new ones.
    pub(crate) fn cancel_all(&self) {
        let mut state = self.shared.lock();
        state.closed = true;
        let ids: Vec<RequestId> = state.entries.keys().copied().collect();
        for id in ids {
            state.cancel(id);
        }
    }

    /// Moves the outcome out when the request is finished and of `kind`.
    /// Anything else answers `None` and changes nothing.
    pub(crate) fn take(&self, id: RequestId, kind: Kind) -> Option<Outcome> {
        let mut state = self.shared.lock();
        let entry = state.entries.get(&id)?;
        if entry.kind != kind || !matches!(entry.stage, Stage::Done { .. }) {
            return None;
        }
        match state.remove(id)?.stage {
            Stage::Done { outcome, .. } => Some(outcome),
            Stage::Queued | Stage::Running | Stage::Tombstone => None,
        }
    }

    /// Whether the outcome of `id` is waiting to be taken.
    pub(crate) fn is_done(&self, id: RequestId) -> bool {
        let state = self.shared.lock();
        matches!(
            state.entries.get(&id),
            Some(Entry {
                stage: Stage::Done { .. },
                ..
            })
        )
    }

    /// Marks the outcome of `id` as handed to the call that starts now.
    /// `false` when the request is gone, so the lane drops its completion.
    pub(crate) fn deliver(&self, id: RequestId) -> bool {
        let mut state = self.shared.lock();
        match state.entries.get_mut(&id) {
            Some(Entry {
                stage: Stage::Done { delivered, .. },
                ..
            }) => {
                *delivered = true;
                true
            }
            _ => false,
        }
    }

    /// Ends the guest call that carried deliveries: outcomes it did not
    /// take are dropped.
    pub(crate) fn end_call(&self) {
        let mut state = self.shared.lock();
        let delivered: Vec<RequestId> = state
            .entries
            .iter()
            .filter(|(_, entry)| {
                matches!(
                    entry.stage,
                    Stage::Done {
                        delivered: true,
                        ..
                    }
                )
            })
            .map(|(id, _)| *id)
            .collect();
        for id in delivered {
            state.remove(id);
        }
    }
}

impl Shared {
    /// The state lock. A panic never happens while it is held, so a
    /// poisoned lock cannot occur.
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("the table lock is never poisoned")
    }
}

impl State {
    /// Whether one more request of `kind` fits the caps. Finished outcomes
    /// the gadget has not taken and tombstones count: only taking, a call
    /// ending or the work returning frees a slot.
    ///
    /// Sleeps are counted per owner, since each session and the gadget scope
    /// may have `MAX_SLEEPS`; the network requests of every owner share one
    /// count.
    fn check_room_for(&self, kind: Kind, owner: RequestOwner) -> Result<(), StartRefusal> {
        let sleeps = self
            .entries
            .values()
            .filter(|entry| entry.kind == Kind::Sleep && entry.owner == owner)
            .count();
        let network = self
            .entries
            .values()
            .filter(|entry| entry.kind.is_network())
            .count();
        let transforms = self
            .entries
            .values()
            .filter(|entry| entry.kind == Kind::Transform)
            .count();
        match kind {
            Kind::Transform if transforms >= MAX_TRANSFORMS => Err(StartRefusal::TooManyTransforms),
            Kind::Sleep if sleeps >= MAX_SLEEPS => Err(StartRefusal::TooManySleeps),
            Kind::Http | Kind::Command | Kind::Metadata
                if network >= MAX_RUNNING_NETWORK_REQUESTS + MAX_WAITING_NETWORK_REQUESTS =>
            {
                Err(StartRefusal::TooManyRequests)
            }
            _ => Ok(()),
        }
    }

    fn remove(&mut self, id: RequestId) -> Option<Entry> {
        let entry = self.entries.remove(&id)?;
        if let Stage::Done { bytes, .. } = entry.stage {
            *self.held(entry.kind).0 -= bytes;
        }
        Some(entry)
    }

    /// The count of untaken bytes an outcome of `kind` goes into, and the
    /// bound on it.
    fn held(&mut self, kind: Kind) -> (&mut usize, usize) {
        match kind {
            Kind::Transform => (&mut self.held_picture_bytes, MAX_HELD_PICTURE_BYTES),
            _ => (&mut self.held_bytes, MAX_HELD_BYTES),
        }
    }

    /// Ends one request, or turns it into a tombstone when its work runs
    /// and cannot be ended. A request still waiting for its permit has no
    /// work to end, so it goes whatever its `Stop` says.
    fn cancel(&mut self, id: RequestId) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        let running = matches!(entry.stage, Stage::Running);
        match entry.stop.take() {
            Some(Stop::RunsOn) if running => {
                entry.stage = Stage::Tombstone;
                return;
            }
            Some(Stop::Kill(kill)) => {
                // The receiver is gone when the work has ended already.
                torchsnap_base::best_effort::discard(kill.send(()), "the work may have ended");
            }
            Some(Stop::Drop | Stop::RunsOn) | None => {}
        }
        // Wakes the task, which gives up its place in the queue or drops
        // the future. The receiver is gone when the task has ended.
        torchsnap_base::best_effort::discard(entry.cancel.send(true), "the task may have ended");
        self.remove(id);
    }
}

/// The task of one request: wait for a permit, run the work, record the
/// outcome and tell the lane.
async fn run(
    shared: Arc<Shared>,
    id: RequestId,
    kind: Kind,
    future: Pin<Box<dyn Future<Output = Outcome> + Send>>,
    ends_by_drop: bool,
    mut cancelled: watch::Receiver<bool>,
) {
    let permit = if kind.is_network() {
        tokio::select! {
            permit = Arc::clone(&shared.permits).acquire_owned() => {
                Some(permit.expect("the semaphore is never closed"))
            }
            _ = cancelled.wait_for(|cancelled| *cancelled) => return,
        }
    } else {
        None
    };
    // A cancel that landed together with the permit has removed the entry:
    // the work never begins.
    if !shared.begin(id) {
        return;
    }

    let outcome = if ends_by_drop {
        tokio::select! {
            outcome = future => outcome,
            _ = cancelled.wait_for(|cancelled| *cancelled) => return,
        }
    } else {
        future.await
    };
    drop(permit);

    shared.finish(id, outcome);
}

impl Shared {
    /// Marks a request that holds its permit as running, which is what a
    /// cancel tells from a queued one. `false` when the request was
    /// cancelled and is gone.
    fn begin(&self, id: RequestId) -> bool {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(&id) else {
            return false;
        };
        if matches!(entry.stage, Stage::Queued) {
            entry.stage = Stage::Running;
        }
        true
    }

    /// Records the outcome of a request whose work ended and reports the
    /// completion, unless the request was cancelled meanwhile.
    fn finish(&self, id: RequestId, outcome: Outcome) {
        let completion = {
            let mut state = self.lock();
            let Some(entry) = state.entries.get(&id) else {
                return;
            };
            if matches!(entry.stage, Stage::Tombstone) {
                state.remove(id);
                return;
            }
            let kind = entry.kind;
            let owner = entry.owner;
            let stamp = entry
                .stamp
                .filter(|stamp| kind.lends_stamp() && stamp.is_alive(self.clock.now()));

            let mut outcome = outcome;
            let mut bytes = outcome.held_bytes();
            let (held, bound) = state.held(kind);
            if *held + bytes > bound {
                outcome = outcome.replaced_by_over_cap_error();
                bytes = outcome.held_bytes();
            }
            *held += bytes;
            if let Some(entry) = state.entries.get_mut(&id) {
                entry.stage = Stage::Done {
                    outcome,
                    bytes,
                    delivered: false,
                };
            }
            Completion { id, owner, stamp }
        };
        // Outside the lock: the lane takes its own lock to queue it.
        (self.ready)(completion);
    }
}

impl Outcome {
    /// What the outcome costs while it waits to be taken.
    fn held_bytes(&self) -> usize {
        match self {
            Self::Http(Ok(response)) => response.body.len(),
            Self::Command(Ok(result)) => result.stdout.len() + result.stderr.len(),
            Self::Launchables(Ok(found)) => found.iter().map(text_bytes).sum(),
            Self::Command(Err(CommandError::OutputTooLarge((stdout, stderr)))) => {
                stdout.len() + stderr.len()
            }
            Self::Http(Err(_))
            | Self::Command(Err(_))
            | Self::Metadata(_)
            | Self::Slept
            | Self::Pick(_)
            | Self::SystemAction(_)
            | Self::DarkMode(_)
            | Self::Launchables(Err(_))
            | Self::Transform(Err(_)) => 0,
            Self::Transform(Ok(transformed)) => transformed.bytes.len(),
        }
    }

    /// The error that stands in for an outcome the gadget left too many
    /// bytes of.
    fn replaced_by_over_cap_error(self) -> Self {
        let message = "the outcome was dropped: the gadget holds more than 32 MiB of untaken \
                       outcomes"
            .to_owned();
        match self {
            Self::Http(_) => Self::Http(Err(HttpError::Other(message))),
            Self::Command(_) => Self::Command(Err(CommandError::SpawnFailed(message))),
            Self::Launchables(_) => Self::Launchables(Err(LaunchablesError::Other(message))),
            Self::Transform(_) => Self::Transform(Err(ImageError::Other(
                "the picture was dropped: the gadget holds more than 512 MiB of untaken pictures"
                    .to_owned(),
            ))),
            other @ (Self::Metadata(_)
            | Self::Slept
            | Self::Pick(_)
            | Self::SystemAction(_)
            | Self::DarkMode(_)) => other,
        }
    }
}

/// The bytes of the texts of one launchable.
fn text_bytes(launchable: &Launchable) -> usize {
    launchable.id.len()
        + launchable.name.len()
        + launchable.keywords.iter().map(String::len).sum::<usize>()
        + launchable.path.as_ref().map_or(0, String::len)
        + launchable.icon.reference.len()
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "requests_refusal_text_tests.rs"]
mod refusal_text_tests;
