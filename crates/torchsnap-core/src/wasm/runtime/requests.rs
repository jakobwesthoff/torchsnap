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
#[cfg(test)]
use std::time::Duration;

use tokio::sync::{Semaphore, oneshot, watch};

use crate::wasm::bindings::torchsnap::host::command::{CommandError, CommandResult};
use crate::wasm::bindings::torchsnap::host::http::{HttpError, HttpResponse};
use crate::wasm::bindings::torchsnap::host::website_metadata::{
    LookupResult, WebsiteMetadataError,
};

use super::clock::Clock;
use super::limits::GuestExport;
use crate::views::SessionId;

pub(crate) type RequestId = u64;

/// Who a request belongs to. Requests are looked up by id only: the
/// gadget is one trust domain, and its executor is shared by all owners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RequestOwner {
    Gadget,
    Session(SessionId),
}

/// How many HTTP requests, commands and website lookups run at once.
pub(crate) const RUNNING_NETWORK_REQUESTS: usize = 4;
/// How many of them wait for a slot to run.
pub(crate) const WAITING_NETWORK_REQUESTS: usize = 32;
/// How many sleeps the gadget scope, and each session, may have.
const SLEEPS: usize = 16;
/// How many bytes of outcomes the gadget may leave untaken.
const HELD_BYTES: usize = 32 * 1024 * 1024;
pub(crate) use crate::gadgets::UserStamp as Stamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Http,
    Command,
    Metadata,
    Sleep,
}

/// What a finished request holds until the gadget takes it.
#[derive(Debug)]
pub(crate) enum Outcome {
    Http(Result<HttpResponse, HttpError>),
    Command(Result<CommandResult, CommandError>),
    Metadata(Result<LookupResult, WebsiteMetadataError>),
    Slept,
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

pub(crate) struct Work {
    pub(crate) kind: Kind,
    pub(crate) future: Pin<Box<dyn Future<Output = Outcome> + Send>>,
    pub(crate) stop: Stop,
}

/// A request that finished, for the lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Completion {
    pub(crate) id: RequestId,
    pub(crate) owner: RequestOwner,
    /// The inherited stamp, still within its ten seconds.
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
}

impl std::fmt::Display for StartRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TurningOff => f.write_str("the gadget is being turned off"),
            Self::ViewClosed => f.write_str("the view is closed"),
            Self::TooManySleeps => write!(f, "too many sleeps: at most {SLEEPS} at once"),
            Self::TooManyRequests => write!(
                f,
                "too many requests: at most {RUNNING_NETWORK_REQUESTS} run and \
                 {WAITING_NETWORK_REQUESTS} wait"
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
                permits: Arc::new(Semaphore::new(RUNNING_NETWORK_REQUESTS)),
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
        let Work { kind, future, stop } = work;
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
                    // A sleep needs no permit, so it runs from the start.
                    stage: if kind == Kind::Sleep {
                        Stage::Running
                    } else {
                        Stage::Queued
                    },
                    cancel,
                    stop: Some(stop),
                },
            );
            id
        };

        crate::runtime::spawn(run(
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
    /// may have `SLEEPS`; the network requests of every owner share one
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
            .filter(|entry| entry.kind != Kind::Sleep)
            .count();
        match kind {
            Kind::Sleep if sleeps >= SLEEPS => Err(StartRefusal::TooManySleeps),
            Kind::Http | Kind::Command | Kind::Metadata
                if network >= RUNNING_NETWORK_REQUESTS + WAITING_NETWORK_REQUESTS =>
            {
                Err(StartRefusal::TooManyRequests)
            }
            _ => Ok(()),
        }
    }

    fn remove(&mut self, id: RequestId) -> Option<Entry> {
        let entry = self.entries.remove(&id)?;
        if let Stage::Done { bytes, .. } = entry.stage {
            self.held_bytes -= bytes;
        }
        Some(entry)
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
                crate::best_effort::discard(kill.send(()), "the work may have ended");
            }
            Some(Stop::Drop | Stop::RunsOn) | None => {}
        }
        // Wakes the task, which gives up its place in the queue or drops
        // the future. The receiver is gone when the task has ended.
        crate::best_effort::discard(entry.cancel.send(true), "the task may have ended");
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
    let permit = if kind == Kind::Sleep {
        None
    } else {
        tokio::select! {
            permit = Arc::clone(&shared.permits).acquire_owned() => {
                Some(permit.expect("the semaphore is never closed"))
            }
            _ = cancelled.wait_for(|cancelled| *cancelled) => return,
        }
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
                .filter(|stamp| kind != Kind::Sleep && stamp.is_alive(self.clock.now()));

            let mut outcome = outcome;
            let mut bytes = outcome.held_bytes();
            if state.held_bytes + bytes > HELD_BYTES {
                outcome = outcome.replaced_by_over_cap_error();
                bytes = outcome.held_bytes();
            }
            state.held_bytes += bytes;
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
            Self::Command(Err(CommandError::OutputTooLarge((stdout, stderr)))) => {
                stdout.len() + stderr.len()
            }
            Self::Http(Err(_)) | Self::Command(Err(_)) | Self::Metadata(_) | Self::Slept => 0,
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
            other @ (Self::Metadata(_) | Self::Slept) => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::super::clock::FakeClock;
    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    struct Harness {
        table: RequestTable,
        clock: Arc<FakeClock>,
        ids: Arc<AtomicU64>,
        completions: mpsc::Receiver<Completion>,
    }

    fn table_over(
        ids: &Arc<AtomicU64>,
        clock: &Arc<FakeClock>,
    ) -> (RequestTable, mpsc::Receiver<Completion>) {
        let (sender, completions) = mpsc::channel();
        let sender = Mutex::new(sender);
        let table = RequestTable::new(Arc::clone(ids), clock.clone(), move |completion| {
            sender
                .lock()
                .expect("the sender lock is never poisoned")
                .send(completion)
                .expect("the test listens");
        });
        (table, completions)
    }

    fn harness() -> Harness {
        let ids = Arc::new(AtomicU64::new(0));
        let clock = FakeClock::new();
        let (table, completions) = table_over(&ids, &clock);
        Harness {
            table,
            clock,
            ids,
            completions,
        }
    }

    /// Reports that the work ended, finished or dropped.
    struct EndGuard(mpsc::Sender<()>);

    impl Drop for EndGuard {
        fn drop(&mut self) {
            crate::best_effort::discard(self.0.send(()), "the test may have stopped listening");
        }
    }

    /// The test's hold on a fake worker.
    struct Probe {
        started: mpsc::Receiver<()>,
        ended: mpsc::Receiver<()>,
        release: Option<oneshot::Sender<Outcome>>,
    }

    impl Probe {
        fn wait_started(&self) {
            self.started
                .recv_timeout(WAIT)
                .expect("the work should have started");
        }

        fn has_started(&self) -> bool {
            self.started.try_recv().is_ok()
        }

        fn wait_ended(&self) {
            self.ended
                .recv_timeout(WAIT)
                .expect("the work should have ended");
        }

        fn finish_with(&mut self, outcome: Outcome) {
            self.release
                .take()
                .expect("released once")
                .send(outcome)
                .expect("the work still waits");
        }
    }

    /// A worker that starts, reports it, and waits for the test to let it
    /// finish with a given outcome.
    fn gated(kind: Kind, stop: Stop) -> (Work, Probe) {
        let (started_tx, started) = mpsc::channel();
        let (ended_tx, ended) = mpsc::channel();
        let (release, released) = oneshot::channel();
        let future = Box::pin(async move {
            let _end = EndGuard(ended_tx);
            started_tx.send(()).expect("the test listens");
            released.await.expect("the test lets the work finish")
        });
        (
            Work { kind, future, stop },
            Probe {
                started,
                ended,
                release: Some(release),
            },
        )
    }

    /// [`gated`] that also tells `started` its own number when it starts.
    fn gated_reporting(
        kind: Kind,
        stop: Stop,
        started: &mpsc::Sender<usize>,
        number: usize,
    ) -> (Work, Probe) {
        let (mut work, probe) = gated(kind, stop);
        let inner = work.future;
        let started = started.clone();
        work.future = Box::pin(async move {
            started.send(number).expect("the test listens");
            inner.await
        });
        (work, probe)
    }

    /// A command worker that ends when it is told to, as the real one
    /// does, and reports the end.
    fn killable_command() -> (Work, Probe) {
        let (started_tx, started) = mpsc::channel();
        let (ended_tx, ended) = mpsc::channel();
        let (release, released) = oneshot::channel::<Outcome>();
        let (kill, killed) = oneshot::channel();
        let future = Box::pin(async move {
            let _end = EndGuard(ended_tx);
            started_tx.send(()).expect("the test listens");
            tokio::select! {
                outcome = released => outcome.expect("the test lets the work finish"),
                _ = killed => Outcome::Command(Err(CommandError::SpawnFailed("killed".into()))),
            }
        });
        (
            Work {
                kind: Kind::Command,
                future,
                stop: Stop::Kill(kill),
            },
            Probe {
                started,
                ended,
                release: Some(release),
            },
        )
    }

    fn immediate(kind: Kind, outcome: Outcome) -> Work {
        Work {
            kind,
            future: Box::pin(async move { outcome }),
            stop: Stop::Drop,
        }
    }

    fn pending_lookup() -> Outcome {
        Outcome::Metadata(Ok(LookupResult::Pending))
    }

    fn body_of(bytes: usize) -> Outcome {
        Outcome::Http(Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: vec![0; bytes],
            props: vec![],
        }))
    }

    fn stamp_at(clock: &FakeClock, value: u64) -> Stamp {
        Stamp {
            value,
            user_event_at: clock.now(),
        }
    }

    fn next(completions: &mpsc::Receiver<Completion>) -> Completion {
        completions
            .recv_timeout(WAIT)
            .expect("a completion should arrive")
    }

    /// Whether the table has nothing more to report: a request that
    /// finishes after all earlier ones has been reported, so the earlier
    /// ones that were going to report have done so.
    fn nothing_else_reported(harness: &Harness) -> bool {
        let id = harness
            .table
            .start(
                immediate(Kind::Sleep, Outcome::Slept),
                None,
                RequestOwner::Gadget,
            )
            .expect("the marker starts");
        let marker = next(&harness.completions);
        assert_eq!(marker.id, id);
        harness.table.end_call();
        harness.completions.try_recv().is_err()
    }

    // ─── ids ─────────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn ids_start_at_one() {
        let h = harness();

        let first = h.table.start(
            immediate(Kind::Sleep, Outcome::Slept),
            None,
            RequestOwner::Gadget,
        );
        let second = h.table.start(
            immediate(Kind::Sleep, Outcome::Slept),
            None,
            RequestOwner::Gadget,
        );

        assert_eq!((first, second), (Ok(1), Ok(2)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ids_are_never_minted_twice_across_tables_of_one_slot() {
        let h = harness();
        let first = h
            .table
            .start(
                immediate(Kind::Sleep, Outcome::Slept),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        h.table.cancel_all();

        let (later, _completions) = table_over(&h.ids, &h.clock);
        let second = later
            .start(
                immediate(Kind::Sleep, Outcome::Slept),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");

        assert!(second > first, "{first} then {second}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_table_does_not_answer_an_id_another_table_minted() {
        let h = harness();
        let (other, other_completions) = table_over(&h.ids, &h.clock);
        let foreign = other
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&other_completions);

        assert!(h.table.take(foreign, Kind::Metadata).is_none());
        h.table.cancel(foreign);
        assert!(!h.table.deliver(foreign));
        assert!(
            other.take(foreign, Kind::Metadata).is_some(),
            "the foreign cancel must not touch the owner's entry"
        );
    }

    // ─── take ────────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn take_before_the_work_ends_answers_none_and_after_it_answers_once() {
        let h = harness();
        let (work, mut probe) = gated(Kind::Metadata, Stop::Drop);
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();

        assert!(h.table.take(id, Kind::Metadata).is_none());
        probe.finish_with(pending_lookup());
        assert_eq!(next(&h.completions).id, id);

        assert!(matches!(
            h.table.take(id, Kind::Metadata),
            Some(Outcome::Metadata(Ok(LookupResult::Pending)))
        ));
        assert!(h.table.take(id, Kind::Metadata).is_none(), "taken once");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn take_with_the_wrong_kind_answers_none_and_keeps_the_outcome() {
        let h = harness();
        let id = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        assert!(h.table.take(id, Kind::Http).is_none());
        assert!(h.table.take(id, Kind::Command).is_none());
        assert!(h.table.take(id, Kind::Metadata).is_some());
    }

    // ─── caps ────────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn at_most_four_network_requests_run_at_once_and_the_rest_wait() {
        let h = harness();
        let mut probes = Vec::new();
        // The first four are started one by one: the tasks run on several
        // threads, so six started at once would not take the permits in the
        // order they were started.
        for _ in 0..4 {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probe.wait_started();
            probes.push(probe);
        }
        // Counted, not waited for: a fifth permit would show only as a
        // request that starts, and a request that has not started yet looks
        // the same as one that never will.
        assert_eq!(h.table.free_permits(), 0, "four requests hold all permits");
        // The two waiting tasks ask for a permit in whichever order the
        // threads run them, so which of them gets the freed permit is not
        // fixed. Both report to one channel.
        let (first_to_run, order) = mpsc::channel();
        for n in 4..6 {
            let (work, probe) = gated_reporting(Kind::Http, Stop::Drop, &first_to_run, n);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probes.push(probe);
        }
        assert!(
            !probes[4].has_started() && !probes[5].has_started(),
            "a fifth request ran while four held the permits"
        );

        probes[0].finish_with(body_of(1));

        let next_in_line = order.recv_timeout(WAIT).expect("a waiting request starts");
        assert_eq!(
            h.table.free_permits(),
            0,
            "one freed permit started two requests"
        );
        probes[next_in_line].wait_started();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_thirty_seventh_network_request_is_refused() {
        let h = harness();
        let mut probes = Vec::new();
        for n in 1..=36 {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .unwrap_or_else(|e| panic!("request {n} is refused: {e}"));
            probes.push(probe);
        }

        let (work, _probe) = gated(Kind::Command, Stop::Drop);
        let refused = h.table.start(work, None, RequestOwner::Gadget);

        assert_eq!(
            refused.expect_err("4 running and 32 waiting are the limit"),
            StartRefusal::TooManyRequests
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_seventeenth_sleep_is_refused_and_sleeps_do_not_use_network_slots() {
        let h = harness();
        let mut probes = Vec::new();
        for _ in 0..36 {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probes.push(probe);
        }
        for n in 1..=16 {
            let (work, probe) = gated(Kind::Sleep, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .unwrap_or_else(|e| panic!("sleep {n} is refused: {e}"));
            probes.push(probe);
        }

        let (work, _probe) = gated(Kind::Sleep, Stop::Drop);
        let refused = h.table.start(work, None, RequestOwner::Gadget);

        assert_eq!(
            refused.expect_err("16 sleeps are the limit"),
            StartRefusal::TooManySleeps
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_taken_outcome_frees_its_slot_and_an_untaken_one_stays_counted() {
        let h = harness();
        let mut ids = Vec::new();
        for _ in 0..36 {
            ids.push(
                h.table
                    .start(
                        immediate(Kind::Metadata, pending_lookup()),
                        None,
                        RequestOwner::Gadget,
                    )
                    .expect("starts"),
            );
        }
        for _ in 0..36 {
            next(&h.completions);
        }

        assert!(
            h.table
                .start(
                    immediate(Kind::Metadata, pending_lookup()),
                    None,
                    RequestOwner::Gadget
                )
                .is_err(),
            "finished but untaken outcomes keep their slots"
        );
        h.table.take(ids[0], Kind::Metadata).expect("taken");

        assert!(
            h.table
                .start(
                    immediate(Kind::Metadata, pending_lookup()),
                    None,
                    RequestOwner::Gadget
                )
                .is_ok(),
            "taking frees the slot"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_outcome_delivered_to_a_call_and_not_taken_is_dropped_when_the_call_ends() {
        let h = harness();
        let id = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        assert!(h.table.deliver(id));
        h.table.end_call();

        assert!(h.table.take(id, Kind::Metadata).is_none());
        assert!(!h.table.deliver(id), "the entry is gone");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_outcome_not_delivered_survives_the_end_of_a_call() {
        let h = harness();
        let id = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        h.table.end_call();

        assert!(h.table.take(id, Kind::Metadata).is_some());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn outcomes_beyond_the_held_byte_cap_become_errors() {
        let h = harness();
        let first = h
            .table
            .start(
                immediate(Kind::Http, body_of(20 * 1024 * 1024)),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);
        let second = h
            .table
            .start(
                immediate(Kind::Http, body_of(20 * 1024 * 1024)),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        assert!(matches!(
            h.table.take(first, Kind::Http),
            Some(Outcome::Http(Ok(_)))
        ));
        match h.table.take(second, Kind::Http) {
            Some(Outcome::Http(Err(HttpError::Other(message)))) => {
                assert!(message.contains("32 MiB"), "{message}");
            }
            other => panic!("expected the over-cap error, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn taking_a_big_outcome_makes_room_for_the_next() {
        let h = harness();
        let first = h
            .table
            .start(
                immediate(Kind::Http, body_of(20 * 1024 * 1024)),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);
        h.table.take(first, Kind::Http).expect("taken");

        let second = h
            .table
            .start(
                immediate(Kind::Http, body_of(20 * 1024 * 1024)),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        assert!(matches!(
            h.table.take(second, Kind::Http),
            Some(Outcome::Http(Ok(_)))
        ));
    }

    fn command_output(stdout: usize, stderr: usize) -> Outcome {
        Outcome::Command(Ok(CommandResult {
            exit_code: Some(0),
            signal: None,
            stdout: vec![0; stdout],
            stderr: vec![0; stderr],
            output_incomplete: false,
            props: vec![],
        }))
    }

    fn too_large_command(stdout: usize, stderr: usize) -> Outcome {
        Outcome::Command(Err(CommandError::OutputTooLarge((
            vec![0; stdout],
            vec![0; stderr],
        ))))
    }

    /// Starts `work` for the gadget and waits until its outcome is held.
    fn hold(h: &Harness, work: Work) -> RequestId {
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        next(&h.completions);
        id
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_result_costs_its_stdout_and_stderr_against_the_held_byte_cap() {
        let h = harness();
        // 12 MiB on each pipe is 24 MiB held. Counting one pipe only would
        // leave room for the 12 MiB body below.
        let command = hold(
            &h,
            immediate(Kind::Command, command_output(12 << 20, 12 << 20)),
        );
        let body = hold(&h, immediate(Kind::Http, body_of(12 << 20)));

        assert!(matches!(
            h.table.take(command, Kind::Command),
            Some(Outcome::Command(Ok(_)))
        ));
        assert!(matches!(
            h.table.take(body, Kind::Http),
            Some(Outcome::Http(Err(HttpError::Other(_))))
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_captured_output_of_a_too_large_command_costs_against_the_held_byte_cap() {
        let h = harness();
        let command = hold(
            &h,
            immediate(Kind::Command, too_large_command(12 << 20, 12 << 20)),
        );
        let body = hold(&h, immediate(Kind::Http, body_of(12 << 20)));

        assert!(matches!(
            h.table.take(command, Kind::Command),
            Some(Outcome::Command(Err(CommandError::OutputTooLarge(_))))
        ));
        assert!(matches!(
            h.table.take(body, Kind::Http),
            Some(Outcome::Http(Err(HttpError::Other(_))))
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_outcome_beyond_the_held_byte_cap_becomes_a_spawn_failure_and_costs_nothing()
    {
        let h = harness();
        let first = hold(&h, immediate(Kind::Http, body_of(30 << 20)));
        let command = hold(&h, immediate(Kind::Command, command_output(4 << 20, 0)));
        // The replacement holds no bytes, so a small body still fits.
        let small = hold(&h, immediate(Kind::Http, body_of(1 << 20)));

        match h.table.take(command, Kind::Command) {
            Some(Outcome::Command(Err(CommandError::SpawnFailed(message)))) => {
                assert!(message.contains("32 MiB"), "{message}");
            }
            other => panic!("expected the over-cap error, got {other:?}"),
        }
        assert!(matches!(
            h.table.take(small, Kind::Http),
            Some(Outcome::Http(Ok(_)))
        ));
        assert!(matches!(
            h.table.take(first, Kind::Http),
            Some(Outcome::Http(Ok(_)))
        ));
    }

    // ─── cancel ──────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_drops_a_running_request_and_no_completion_follows() {
        let h = harness();
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();

        h.table.cancel(id);

        probe.wait_ended();
        assert!(h.table.take(id, Kind::Http).is_none());
        assert!(nothing_else_reported(&h));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_of_a_finished_request_makes_its_completion_undeliverable() {
        let h = harness();
        let id = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        assert_eq!(next(&h.completions).id, id);

        h.table.cancel(id);

        assert!(!h.table.deliver(id), "the lane drops the completion");
        assert!(h.table.take(id, Kind::Metadata).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_tells_a_running_command_to_end_and_lets_it_clean_up() {
        let h = harness();
        let (work, probe) = killable_command();
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();

        h.table.cancel(id);

        probe.wait_ended();
        assert!(h.table.take(id, Kind::Command).is_none());
        assert!(nothing_else_reported(&h));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_cancelled_while_it_waits_for_a_slot_never_runs() {
        let h = harness();
        let mut running = Vec::new();
        for _ in 0..4 {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probe.wait_started();
            running.push(probe);
        }
        let (work, queued) = killable_command();
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");

        h.table.cancel(id);
        running[0].finish_with(body_of(1));
        next(&h.completions);

        // The future is dropped before its first poll, so the guard it
        // would have created never exists and the channel just closes.
        assert_eq!(
            queued.ended.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "the queued command should have been dropped unstarted"
        );
        assert!(!queued.has_started(), "a cancelled command must not run");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_lookup_cancelled_while_it_waits_for_a_slot_ends_at_once_and_never_runs() {
        let h = harness();
        let mut running = Vec::new();
        for _ in 0..4 {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probe.wait_started();
            running.push(probe);
        }
        let (work, queued) = gated(Kind::Metadata, Stop::RunsOn);
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        assert_eq!(h.table.open_requests(), 5);

        h.table.cancel(id);

        assert_eq!(
            h.table.open_requests(),
            4,
            "a lookup that never began leaves no tombstone"
        );
        running[0].finish_with(body_of(1));
        next(&h.completions);
        assert_eq!(
            queued.ended.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "the queued lookup should have been dropped unstarted"
        );
        assert!(!queued.has_started(), "a cancelled lookup must not run");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_all_ends_the_lookups_that_wait_for_a_slot() {
        let h = harness();
        let mut running = Vec::new();
        for _ in 0..4 {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probe.wait_started();
            running.push(probe);
        }
        let (work, queued) = gated(Kind::Metadata, Stop::RunsOn);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");

        h.table.cancel_all();

        assert_eq!(h.table.open_requests(), 0);
        assert!(!queued.has_started());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_cancelled_lookup_keeps_its_slot_and_permit_until_the_work_returns() {
        let h = harness();
        let mut lookups = Vec::new();
        for _ in 0..4 {
            let (work, probe) = gated(Kind::Metadata, Stop::RunsOn);
            let id = h
                .table
                .start(work, None, RequestOwner::Gadget)
                .expect("starts");
            probe.wait_started();
            lookups.push((id, probe));
        }
        let (queued_work, queued) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(queued_work, None, RequestOwner::Gadget)
            .expect("starts");

        for (id, _) in &lookups {
            h.table.cancel(*id);
        }
        assert!(
            !queued.has_started(),
            "the cancelled lookups still hold their permits"
        );
        for (id, _) in &lookups {
            assert!(h.table.take(*id, Kind::Metadata).is_none());
        }
        lookups[0].1.finish_with(pending_lookup());

        queued.wait_started();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_outcome_of_a_cancelled_lookup_is_thrown_away_without_a_completion() {
        let h = harness();
        let (work, mut probe) = gated(Kind::Metadata, Stop::RunsOn);
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        h.table.cancel(id);

        probe.finish_with(pending_lookup());
        probe.wait_ended();

        assert!(h.table.take(id, Kind::Metadata).is_none());
        assert!(nothing_else_reported(&h));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_all_ends_everything_and_refuses_new_requests() {
        let h = harness();
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        let done = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        h.table.cancel_all();

        probe.wait_ended();
        assert!(h.table.take(done, Kind::Metadata).is_none());
        assert!(
            h.table
                .start(
                    immediate(Kind::Sleep, Outcome::Slept),
                    None,
                    RequestOwner::Gadget
                )
                .is_err()
        );
    }

    // ─── stamps ──────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn a_completion_carries_the_stamp_the_request_started_with() {
        let h = harness();
        let stamp = stamp_at(&h.clock, 7);
        let id = h
            .table
            .start(
                immediate(Kind::Http, body_of(1)),
                Some(stamp),
                RequestOwner::Gadget,
            )
            .expect("starts");

        let completion = next(&h.completions);

        assert_eq!(
            completion,
            Completion {
                id,
                owner: RequestOwner::Gadget,
                stamp: Some(stamp)
            }
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_completion_after_the_stamp_expired_carries_none() {
        let h = harness();
        let stamp = stamp_at(&h.clock, 7);
        let (work, mut probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, Some(stamp), RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();

        h.clock.advance(Stamp::LIFETIME + Duration::from_millis(1));
        probe.finish_with(body_of(1));

        assert_eq!(next(&h.completions).stamp, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_completion_at_the_end_of_the_ten_seconds_still_carries_the_stamp() {
        let h = harness();
        let stamp = stamp_at(&h.clock, 7);
        let (work, mut probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, Some(stamp), RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();

        h.clock.advance(Stamp::LIFETIME);
        probe.finish_with(body_of(1));

        assert_eq!(next(&h.completions).stamp, Some(stamp));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_sleeps_completion_never_carries_a_stamp() {
        let h = harness();
        let stamp = stamp_at(&h.clock, 7);

        h.table
            .start(
                immediate(Kind::Sleep, Outcome::Slept),
                Some(stamp),
                RequestOwner::Gadget,
            )
            .expect("starts");

        assert_eq!(next(&h.completions).stamp, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_started_without_a_stamp_completes_without_one() {
        let h = harness();

        h.table
            .start(
                immediate(Kind::Http, body_of(1)),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");

        assert_eq!(next(&h.completions).stamp, None);
    }

    // ─── owners ──────────────────────────────────────────

    const SESSION_ONE: RequestOwner = RequestOwner::Session(SessionId(1));
    const SESSION_TWO: RequestOwner = RequestOwner::Session(SessionId(2));

    fn start_gated_sleeps(h: &Harness, owner: RequestOwner, count: usize) -> Vec<Probe> {
        (0..count)
            .map(|n| {
                let (work, probe) = gated(Kind::Sleep, Stop::Drop);
                h.table
                    .start(work, None, owner)
                    .unwrap_or_else(|e| panic!("sleep {n} of {owner:?} is refused: {e}"));
                probe
            })
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_may_start_sleeps_while_the_gadget_scope_holds_sixteen() {
        let h = harness();
        let _gadget = start_gated_sleeps(&h, RequestOwner::Gadget, 16);

        let _session = start_gated_sleeps(&h, SESSION_ONE, 16);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_seventeenth_sleep_of_one_session_is_refused_and_another_session_still_starts() {
        let h = harness();
        let _first = start_gated_sleeps(&h, SESSION_ONE, 16);

        let (work, _probe) = gated(Kind::Sleep, Stop::Drop);
        let refused = h.table.start(work, None, SESSION_ONE);
        assert_eq!(
            refused.expect_err("16 sleeps are the limit of one session"),
            StartRefusal::TooManySleeps
        );

        let _second = start_gated_sleeps(&h, SESSION_TWO, 1);
        let _gadget = start_gated_sleeps(&h, RequestOwner::Gadget, 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn network_requests_are_capped_across_owners() {
        let h = harness();
        let mut probes = Vec::new();
        for n in 0..36 {
            let owner = if n < 20 {
                RequestOwner::Gadget
            } else {
                SESSION_ONE
            };
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table
                .start(work, None, owner)
                .unwrap_or_else(|e| panic!("request {n} is refused: {e}"));
            probes.push(probe);
        }

        for owner in [RequestOwner::Gadget, SESSION_ONE, SESSION_TWO] {
            let (work, _probe) = gated(Kind::Http, Stop::Drop);
            let refusal = h
                .table
                .start(work, None, owner)
                .expect_err("4 running and 32 waiting are the limit of the gadget");
            assert_eq!(refusal, StartRefusal::TooManyRequests, "{owner:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn close_owner_ends_only_that_sessions_requests() {
        let h = harness();
        // An outcome the session never took.
        let untaken = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                SESSION_ONE,
            )
            .expect("starts");
        next(&h.completions);
        // Four running requests hold every permit.
        let mut running = Vec::new();
        for owner in [SESSION_ONE, SESSION_ONE, SESSION_TWO, RequestOwner::Gadget] {
            let (work, probe) = gated(Kind::Http, Stop::Drop);
            h.table.start(work, None, owner).expect("starts");
            probe.wait_started();
            running.push(probe);
        }
        // One of the session's waits for a permit, and a sleep runs.
        let (work, queued) = gated(Kind::Http, Stop::Drop);
        h.table.start(work, None, SESSION_ONE).expect("starts");
        let mut sleeps = start_gated_sleeps(&h, SESSION_ONE, 1);
        sleeps[0].wait_started();
        assert_eq!(h.table.open_requests(), 7);

        h.table.close_owner(SessionId(1));

        running[0].wait_ended();
        running[1].wait_ended();
        sleeps.remove(0).wait_ended();
        assert_eq!(
            h.table.open_requests(),
            2,
            "session two and the gadget keep their requests"
        );
        assert!(h.table.take(untaken, Kind::Metadata).is_none());
        // The freed permits go to a request nobody cancelled, never to the
        // cancelled one that waited.
        let (work, started_after) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        started_after.wait_started();
        assert!(!queued.has_started(), "a cancelled request never begins");
        for kept in &running[2..] {
            assert!(
                kept.ended.try_recv().is_err(),
                "a request of another owner goes on"
            );
        }
        assert!(nothing_else_reported(&h), "no completion follows a close");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_closed_owners_running_lookup_stays_a_tombstone_until_it_returns() {
        let h = harness();
        let mut lookups = Vec::new();
        for _ in 0..4 {
            let (work, probe) = gated(Kind::Metadata, Stop::RunsOn);
            h.table.start(work, None, SESSION_ONE).expect("starts");
            probe.wait_started();
            lookups.push(probe);
        }
        let (queued_work, queued) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(queued_work, None, RequestOwner::Gadget)
            .expect("starts");

        h.table.close_owner(SessionId(1));

        assert_eq!(
            h.table.open_requests(),
            5,
            "four tombstones and the waiting request"
        );
        assert!(
            !queued.has_started(),
            "the lookups still hold their permits"
        );
        lookups[0].finish_with(pending_lookup());
        queued.wait_started();
        assert!(
            nothing_else_reported(&h),
            "the outcome of a closed owner's lookup is thrown away"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_start_for_a_closed_owner_is_refused_until_it_is_forgotten() {
        let h = harness();
        h.table.close_owner(SessionId(1));

        let refused = h
            .table
            .start(immediate(Kind::Sleep, Outcome::Slept), None, SESSION_ONE);
        assert_eq!(refused, Err(StartRefusal::ViewClosed));
        assert_eq!(h.table.open_requests(), 0, "nothing was added");
        assert!(
            h.table
                .start(immediate(Kind::Sleep, Outcome::Slept), None, SESSION_TWO)
                .is_ok(),
            "another session is not affected"
        );
        assert_eq!(h.table.closed_owners(), 1);

        h.table.forget_owner(SessionId(1));
        assert_eq!(h.table.closed_owners(), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_completion_names_its_owner() {
        let h = harness();
        let id = h
            .table
            .start(immediate(Kind::Http, body_of(1)), None, SESSION_TWO)
            .expect("starts");

        let completion = next(&h.completions);

        assert_eq!((completion.id, completion.owner), (id, SESSION_TWO));
    }

    // ─── what a call may do ──────────────────────────────

    #[test]
    fn requests_may_be_started_only_in_enable_update_search_and_the_calls_of_a_view() {
        let starting: Vec<GuestExport> = [
            GuestExport::Enable,
            GuestExport::Disable,
            GuestExport::Search,
            GuestExport::QueryDescribe,
            GuestExport::GadgetEventsUpdate,
            GuestExport::GadgetEventsStats,
            GuestExport::UiDescribe,
            GuestExport::UiOpen,
            GuestExport::UiUpdate,
            GuestExport::UiClose,
        ]
        .into_iter()
        .filter(|export| RequestAccess::of(*export).start)
        .collect();

        assert_eq!(
            starting,
            vec![
                GuestExport::Enable,
                GuestExport::Search,
                GuestExport::GadgetEventsUpdate,
                GuestExport::UiOpen,
                GuestExport::UiUpdate
            ]
        );
    }

    #[test]
    fn stats_may_take_and_cancel_and_describe_disable_and_close_may_only_cancel() {
        assert_eq!(
            RequestAccess::of(GuestExport::GadgetEventsStats),
            RequestAccess {
                start: false,
                take: true,
                cancel: true
            }
        );
        for export in [
            GuestExport::QueryDescribe,
            GuestExport::Disable,
            GuestExport::UiDescribe,
            GuestExport::UiClose,
        ] {
            assert_eq!(
                RequestAccess::of(export),
                RequestAccess {
                    start: false,
                    take: false,
                    cancel: true
                },
                "{export:?}"
            );
        }
    }

    #[test]
    fn a_views_open_and_update_start_take_and_cancel() {
        for export in [GuestExport::UiOpen, GuestExport::UiUpdate] {
            assert_eq!(
                RequestAccess::of(export),
                RequestAccess {
                    start: true,
                    take: true,
                    cancel: true
                },
                "{export:?}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn is_done_looks_without_marking_the_delivery() {
        let h = harness();
        let id = h
            .table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget,
            )
            .expect("starts");
        next(&h.completions);

        assert!(h.table.is_done(id));
        h.table.end_call();

        assert!(h.table.is_done(id), "looking is no delivery");
        h.table.take(id, Kind::Metadata).expect("taken");
        assert!(!h.table.is_done(id));
    }
}

#[cfg(test)]
mod refusal_text_tests {
    use super::*;

    /// What the gadget reads in `start-error.busy` for each case.
    #[test]
    fn each_refusal_says_what_the_gadget_may_read() {
        assert_eq!(
            StartRefusal::TurningOff.to_string(),
            "the gadget is being turned off"
        );
        assert_eq!(StartRefusal::ViewClosed.to_string(), "the view is closed");
        assert!(
            StartRefusal::TooManySleeps
                .to_string()
                .contains("too many sleeps")
        );
        assert!(
            StartRefusal::TooManyRequests
                .to_string()
                .contains("too many requests")
        );
    }
}
