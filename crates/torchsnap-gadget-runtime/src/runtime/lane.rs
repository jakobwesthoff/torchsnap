// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The gadget lane
//
// Everything that reaches a running gadget goes through its lane:
// actions, shortcuts, setting changes, timer ticks, scheduled
// tasks and the completions of requests. The lane queues events,
// merges the ones that may be merged, and feeds them to the guest
// one call at a time from a single drain thread, so the guest sees
// its events in order and no caller waits on the store lock.
//
// Direct events (an action, a settings action, a shortcut, a
// scheduled task) run alone in their own call. The host judges
// the effects of a call by one entry class and one stamp, and a
// guest cannot be trusted to judge a merged call for it. Ticks,
// setting changes and completions between them batch.
//
// The lane also runs the gadget's view sessions (`lane_sessions.rs`),
// taking turns with the gadget scope. Locks are taken in one order:
// the bridge's instance mutex, then its lane slot, then this lane's
// state, then the request table's, then the push into a session's
// channel. A session's message is pushed under the state lock, and a
// push never blocks.
// =========================================================

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use super::clock::Clock;
use super::requests::{RequestId, Stamp};
use crate::gadget_notes::GadgetNotes;
use torchsnap_console::OpId;
use torchsnap_gadget_ui::link::ValidLink;
use torchsnap_host_api::views::{
    Activated, CollectionExcerpt, EndReason, HostView, LinkRefused, MAX_WOKEN, OpenRefused,
    OpenView, QueuedEvent, SessionId, SessionOutcome, TaskSignal, UiEvent, UiQueued, ViewSessions,
    ViewSink,
};

#[path = "lane_sessions.rs"]
mod sessions;

#[cfg(test)]
pub(crate) use sessions::MAX_UNDELIVERED;
use sessions::{Mark, SessionTimers, SessionWork, Sessions};

/// How long a `notify` waits after a UI call of the gadget ended, so a view
/// that notifies from its own call does not drive itself in a loop.
pub const NOTIFY_DELAY: Duration = Duration::from_millis(50);

/// What reaches the guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The `command` of an action on one of the gadget's results.
    Action(String),
    /// The `message` value of a settings page action item.
    SettingsAction(String),
    /// A setting of the gadget changed.
    Setting { key: String, value: String },
    /// A shortcut id from `[[shortcuts]]`.
    Shortcut(String),
    /// A schedule id from `[schedules.<id>]` is due.
    Scheduled(String),
    /// A request the gadget started has finished.
    Completed(RequestId),
    /// A timer of the gadget fired.
    Tick(String),
}

/// The text of an event in the console's `events` field: its kind word and
/// its identifying part, as the gadget got them. A completion's request is
/// the thread `request:<id>` of the record, not part of the text.
impl std::fmt::Display for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Action(command) => write!(f, "action {command}"),
            Event::SettingsAction(message) => write!(f, "settings-action {message}"),
            Event::Setting { key, value } => write!(f, "setting {key}={value}"),
            Event::Shortcut(id) => write!(f, "shortcut {id}"),
            Event::Scheduled(id) => write!(f, "scheduled {id}"),
            Event::Completed(_) => f.write_str("completed"),
            Event::Tick(id) => write!(f, "tick {id}"),
        }
    }
}

/// An event with the stamp of the user interaction behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub event: Event,
    pub stamp: Option<Stamp>,
}

/// The newest stamp among the events: the one a request started in their
/// call inherits.
pub fn call_stamp(events: &[Queued]) -> Option<Stamp> {
    events
        .iter()
        .filter_map(|queued| queued.stamp)
        .max_by_key(|stamp| stamp.value)
}

/// The console thread of a gadget's timer: the calls its ticks start are in
/// it, whichever tick it is.
pub(crate) fn timer_thread(key: &str) -> torchsnap_console::ThreadKey {
    torchsnap_console::ThreadKey::new(torchsnap_console::ThreadKind::Timer, key)
}

/// The console thread of a scheduled task: every run of the task, and its
/// record, is in it.
pub(crate) fn task_thread(name: &str) -> torchsnap_console::ThreadKey {
    torchsnap_console::ThreadKey::new(torchsnap_console::ThreadKind::Task, name)
}

/// What one guest call answered, with the console operation it ran under.
/// `op` is `None` when the console was off or no call started.
pub struct Called<U> {
    pub result: Result<U, String>,
    pub op: Option<OpId>,
}

impl<U> From<Result<U, String>> for Called<U> {
    /// An answer of a target whose calls have no operation.
    fn from(result: Result<U, String>) -> Self {
        Self { result, op: None }
    }
}

/// What the lane drives. The bridge implements it over the guest.
pub trait LaneTarget: Send + Sync + 'static {
    type Update: Send + 'static;
    type Stats: Send + 'static;

    /// One guest call with these events, oldest first, or none.
    fn update(&self, events: &[Queued]) -> Called<Self::Update>;

    /// A stats call for a settings page item.
    fn stats(&self, item: &str) -> Result<Self::Stats, String>;

    /// Whether the update asks to be called again because tasks are still
    /// ready.
    fn wants_wake(update: &Self::Update) -> bool;

    /// The sessions whose tasks the update woke.
    fn woken(_update: &Self::Update) -> Vec<SessionId> {
        Vec::new()
    }

    /// Whether the gadget is to be called once more after a view's close,
    /// since dropping the view's tasks can have woken a task of another
    /// owner.
    fn after_close(&self) -> bool {
        false
    }

    /// Applies what every call brings: the subscriptions, the effects of a
    /// background call. Runs before the result goes to a waiting caller.
    /// `op` is the console operation of the call, which the records about
    /// its answer join.
    fn settle(&self, events: &[Queued], op: Option<OpId>, result: &Result<Self::Update, String>);

    /// The answer of a call whose caller gave up waiting, `took` after it
    /// started. Runs after `settle`.
    fn settle_late(
        &self,
        events: &[Queued],
        op: Option<OpId>,
        result: Result<Self::Update, String>,
        took: Duration,
    );

    /// Marks the outcome of a request as handed to the coming call.
    /// `false` when the request is gone, so its completion is dropped.
    fn deliver(&self, id: RequestId) -> bool;

    /// A guest call is over.
    fn end_call(&self);

    /// The open of a view session: the guest call and what the host makes
    /// of its answer, validated.
    fn open_session(&self, id: SessionId, request: &OpenView) -> SessionOutcome;

    /// A call of an open session with its events, oldest first, and what
    /// the host tells the view beside them.
    fn update_session(&self, id: SessionId, events: &[UiQueued], host: &HostView)
    -> SessionOutcome;

    /// The view of a session hears that the session ended.
    fn close_session(&self, id: SessionId);

    /// Session `id` ended while a call of it may still be inside the
    /// guest, or before one that is queued for it ran. Runs under the lane's
    /// lock, as does everything the lane tells its target about a session's
    /// phase.
    fn session_closed(&self, _id: SessionId) {}

    /// No call of session `id` can run any more.
    fn session_forgotten(&self, _id: SessionId) {}

    /// A completion the lane did not queue, as its session ended or the lane
    /// closed: the request's outcome is no use to anybody. Runs outside the
    /// lane's lock.
    fn drop_completion(&self, _request: RequestId) {}

    /// Open a markdown link of a view of the gadget, as its permissions
    /// allow, off the caller's thread. Runs outside the lane's lock.
    fn open_link(&self, link: &ValidLink) -> Result<(), LinkRefused>;

    /// Gadget-wide effects a view call asked for (`rerun-query`,
    /// `report-problem`, `clear-problem`), carried out as a background
    /// call's are.
    fn honour_view_effects(&self, op: Option<OpId>, effects: Vec<torchsnap_gadget_ui::Effect>);

    fn warn(&self, message: &str);

    /// A warning about one view session, so the target can write it in the
    /// session's console thread. A target that has no threads takes it as
    /// any other warning.
    fn warn_session(&self, _session: SessionId, message: &str) {
        self.warn(message);
    }

    fn debug(&self, message: &str);
}

/// A warning of the lane, and the view session it is about when it is about
/// one. The target writes a session's warning in the session's thread.
struct Warning {
    session: Option<SessionId>,
    text: String,
}

impl Warning {
    fn of_gadget(text: String) -> Self {
        Self {
            session: None,
            text,
        }
    }

    fn of_session(session: SessionId, text: String) -> Self {
        Self {
            session: Some(session),
            text,
        }
    }

    fn tell(&self, target: &impl LaneTarget) {
        match self.session {
            Some(session) => target.warn_session(session, &self.text),
            None => target.warn(&self.text),
        }
    }
}

/// Runs a closure after a delay. The host's runtime in production, a test's
/// hand in tests.
pub trait Timers: Send + Sync {
    /// Arms `job` and returns the handle that ends it before it fires.
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel;
}

/// Ends a timer that has not fired yet, so its task does not sleep out
/// the rest of a long delay. Dropping the handle leaves the timer armed.
pub struct TimerCancel(Option<Box<dyn FnOnce() + Send>>);

impl TimerCancel {
    pub fn new(cancel: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(cancel)))
    }

    /// For a fake timer nobody needs to end early.
    #[cfg(any(test, feature = "test-support"))]
    pub fn none() -> Self {
        Self(None)
    }

    pub fn cancel(self) {
        if let Some(cancel) = self.0 {
            cancel();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaneError {
    /// The gadget was turned off.
    Closed,
    /// The job did not start in time and was removed.
    NotStarted,
    /// The call started and did not answer in time.
    NoAnswer,
    /// The guest or the host code panicked.
    Panicked,
    /// The guest call returned an error.
    Failed(String),
}

pub struct LaneConfig {
    /// How long an awaiting caller waits for its job to start.
    pub start_wait: Duration,
    /// Added to the answer wait before a caller gives up on its answer.
    pub answer_margin: Duration,
    /// The delay before a self-wake call.
    pub wake_floor: Duration,
}

impl Default for LaneConfig {
    fn default() -> Self {
        Self {
            start_wait: Duration::from_secs(3),
            answer_margin: Duration::from_secs(2),
            wake_floor: Duration::from_millis(50),
        }
    }
}

/// How many self-wakes in a row are a gadget that never settles.
const RUNAWAY_WAKES: u32 = 200;

/// How many wakes of another owner, since the last call that carried an
/// event, run at once.
const IMMEDIATE_CROSS_WAKES: u32 = 8;

/// Counts a wake of another owner, and words the record once, at the 200th.
fn count_cross_wake<T: LaneTarget>(state: &mut State<T>) -> Option<String> {
    state.cross_wakes += 1;
    (state.cross_wakes == RUNAWAY_WAKES).then(|| {
        format!(
            "the gadget's views and tasks keep waking each other: {RUNAWAY_WAKES} wakes in a row without an event"
        )
    })
}

pub struct GadgetLane<T: LaneTarget> {
    shared: Arc<Shared<T>>,
}

struct Shared<T: LaneTarget> {
    target: Arc<T>,
    /// Mints session ids. It belongs to the gadget's slot, so the lane of a
    /// later instance goes on counting where this one stopped.
    session_ids: Arc<AtomicU64>,
    clock: Arc<dyn Clock>,
    timers: Arc<dyn Timers>,
    config: LaneConfig,
    /// Holds back the footer lines of the gadget's sessions.
    notes: GadgetNotes,
    state: Mutex<State<T>>,
    /// Signalled on every change of the state that a waiter may look for.
    changed: Condvar,
}

struct State<T: LaneTarget> {
    pending: VecDeque<Job<T>>,
    draining: bool,
    closed: bool,
    /// A `Wake` job is queued.
    wake_queued: bool,
    /// A timer will queue a `Wake` job.
    wake_timed: bool,
    consecutive_wakes: u32,
    /// How many times a call woke another owner since the last call that
    /// carried an event.
    cross_wakes: u32,
    /// A held lane queues without draining until `open`.
    opened: bool,
    sessions: Sessions,
    /// The session whose call ran last, so the sessions take turns.
    last_session: Option<SessionId>,
    /// The last call was the gadget scope's.
    last_was_gadget: bool,
    /// A view call of the gadget runs.
    ui_call_running: bool,
    /// When the last view call ended.
    ui_call_ended: Option<Instant>,
    /// A timer will release the held `notify` messages.
    release_armed: bool,
    /// Messages wait for the running view call to end.
    release_after_call: bool,
    /// The footer lines of the sessions held back and reported.
    held_lines: sessions::HeldLines,
}

/// A caller that waits for its job.
struct Awaiter<R> {
    /// `PENDING` until the drain picks the job or the caller gives up.
    state: Arc<AtomicU8>,
    started: Sender<()>,
    reply: Sender<Result<R, LaneError>>,
}

const PENDING: u8 = 0;
const STARTED: u8 = 1;
const ABANDONED: u8 = 2;
/// The lane took the answer to the caller. A caller that times out after
/// this waits for the answer, which is on its way.
const ANSWERED: u8 = 3;

enum Job<T: LaneTarget> {
    Batch(Vec<Queued>),
    Direct(Queued, Option<Awaiter<T::Update>>),
    Stats(String, Awaiter<T::Stats>),
    Wake,
}

impl<T: LaneTarget> GadgetLane<T> {
    #[cfg(test)]
    pub fn new(
        target: Arc<T>,
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
        config: LaneConfig,
    ) -> Self {
        Self::build(target, clock, timers, config, true, Arc::default())
    }

    fn build(
        target: Arc<T>,
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
        config: LaneConfig,
        opened: bool,
        session_ids: Arc<AtomicU64>,
    ) -> Self {
        Self {
            shared: Arc::new_cyclic(|shared: &Weak<Shared<T>>| {
                let lane = Weak::clone(shared);
                let sessions = Sessions::new(SessionTimers {
                    timers: Arc::clone(&timers),
                    fire: Arc::new(move |id, key| {
                        lane.upgrade()
                            .is_some_and(|lane| lane.tick_session(id, key))
                    }),
                });
                Shared {
                    target,
                    session_ids,
                    notes: GadgetNotes::new(Arc::clone(&clock)),
                    clock,
                    timers,
                    config,
                    state: Mutex::new(State {
                        pending: VecDeque::new(),
                        draining: false,
                        closed: false,
                        wake_queued: false,
                        wake_timed: false,
                        consecutive_wakes: 0,
                        cross_wakes: 0,
                        opened,
                        sessions,
                        last_session: None,
                        last_was_gadget: false,
                        ui_call_running: false,
                        ui_call_ended: None,
                        release_armed: false,
                        release_after_call: false,
                        held_lines: sessions::HeldLines::default(),
                    }),
                    changed: Condvar::new(),
                }
            }),
        }
    }

    /// A lane that queues but runs nothing until `open`. The bridge holds
    /// the lane of an instance while the instance starts, so the events that
    /// arrive meanwhile (a finished request, a setting change) reach the
    /// gadget only after its first update.
    pub fn new_held(
        target: Arc<T>,
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
        config: LaneConfig,
        session_ids: Arc<AtomicU64>,
    ) -> Self {
        Self::build(target, clock, timers, config, false, session_ids)
    }

    /// Lets a held lane run what it has queued.
    pub fn open(&self) {
        let mut state = self.shared.lock();
        state.opened = true;
        self.shared.start_drain(&mut state);
    }

    /// Stops the lane from starting calls again until `open`, so a test
    /// decides what is queued behind a call that does not run yet.
    #[cfg(test)]
    pub fn hold(&self) {
        self.shared.lock().opened = false;
    }

    /// Queues an event and returns at once. Never waits for the guest.
    pub fn enqueue(&self, queued: Queued) {
        self.shared.push(|state| match queued.event {
            Event::Action(_)
            | Event::SettingsAction(_)
            | Event::Shortcut(_)
            | Event::Scheduled(_) => state.pending.push_back(Job::Direct(queued, None)),
            Event::Setting { .. } | Event::Tick(_) | Event::Completed(_) => {
                state.merge(queued);
            }
        });
    }

    /// Queues a direct event and waits for the answer of its own call:
    /// `answer_wait` and the margin once the call started. A call that runs
    /// longer goes on without its caller.
    pub fn run_awaited(
        &self,
        queued: Queued,
        answer_wait: Duration,
    ) -> Result<T::Update, LaneError> {
        let (awaiter, waiting) = awaiter();
        if !self.shared.push(|state| {
            state.pending.push_back(Job::Direct(queued, Some(awaiter)));
        }) {
            return Err(LaneError::Closed);
        }
        waiting.wait(&self.shared.config, answer_wait)
    }

    /// Queues a stats call and waits for it as [`Self::run_awaited`] does.
    pub fn run_stats(&self, item: &str, answer_wait: Duration) -> Result<T::Stats, LaneError> {
        let (awaiter, waiting) = awaiter();
        if !self.shared.push(|state| {
            state
                .pending
                .push_back(Job::Stats(item.to_owned(), awaiter));
        }) {
            return Err(LaneError::Closed);
        }
        waiting.wait(&self.shared.config, answer_wait)
    }

    /// A `notify` of the gadget for its session `session`, or for every
    /// open session when `None`. Returns at once. While a view call of the
    /// gadget runs, and for `NOTIFY_DELAY` after it ended, the message waits.
    pub fn notify(&self, session: Option<SessionId>, message: &str) {
        let mut state = self.shared.lock();
        if state.closed {
            return;
        }
        let now = self.shared.clock.now();
        let hold = state.ui_call_running
            || state
                .ui_call_ended
                .is_some_and(|ended| now.saturating_duration_since(ended) < NOTIFY_DELAY);
        let notified = state.sessions.notify(session, message, hold);
        if notified.held > 0 {
            self.shared.arm_release(&mut state, now);
        }
        if notified.queued > 0 {
            self.shared.changed.notify_all();
            self.shared.start_drain(&mut state);
        }
        drop(state);
        if notified.dropped > 0 {
            self.shared.target.warn(&format!(
                "Dropped a notify for {} sessions: each holds {} undelivered messages",
                notified.dropped,
                sessions::MAX_UNDELIVERED
            ));
        }
        if notified == sessions::Notified::default() {
            self.shared
                .target
                .debug("a notify found no open session of the gadget");
        }
    }

    /// A request a task of session `id` started is done. It joins the
    /// session's next call, behind what waits for it; a session that takes
    /// none any more, or a closed lane, leaves the outcome to the target.
    pub fn session_completed(&self, id: SessionId, request: RequestId, stamp: Option<Stamp>) {
        let queued = {
            let mut state = self.shared.lock();
            let queued = !state.closed && state.sessions.completed(id, request, stamp);
            if queued {
                self.shared.changed.notify_all();
                self.shared.start_drain(&mut state);
            }
            queued
        };
        if !queued {
            self.shared.target.drop_completion(request);
        }
    }

    /// A task of a native view reports. A finished one joins its session's
    /// next call as an event of the host's; a panic ends the session; a
    /// warning goes to the target.
    pub fn native_task(&self, session: SessionId, signal: TaskSignal) {
        match signal {
            TaskSignal::Done(task) => {
                let mut state = self.shared.lock();
                if !state.closed && state.sessions.task_done(session, task) {
                    self.shared.changed.notify_all();
                    self.shared.start_drain(&mut state);
                }
            }
            TaskSignal::Panicked => {
                let mut state = self.shared.lock();
                if state.closed {
                    return;
                }
                if let Some((sink, message)) = state.sessions.task_failed(session) {
                    torchsnap_base::best_effort::discard(
                        sink.send(message),
                        "the launcher may have dropped its receiver",
                    );
                    self.shared.tell_target_of_marks(&mut state);
                    self.shared.changed.notify_all();
                    self.shared.start_drain(&mut state);
                }
            }
            TaskSignal::Warning(text) => self.shared.target.warn_session(session, &text),
        }
    }

    /// Asks for one call with no events, coalesced with one already asked.
    pub fn request_wake(&self) {
        self.shared.push(State::push_wake);
    }

    /// Drops the queue, answers waiting callers with `Closed` and refuses
    /// everything from now on. A call that runs is not stopped. The sessions
    /// end as the gadget was turned off.
    #[cfg(test)]
    pub fn close(&self) {
        self.close_with(EndReason::Disabled);
    }

    /// [`GadgetLane::close`], with the reason every open view hears in its
    /// `Ended`. It takes the lock the end of a session call takes, so no
    /// `Update` of a session follows its `Ended`. A second call finds no
    /// session left.
    pub fn close_with(&self, reason: EndReason) {
        let mut state = self.shared.lock();
        state.sessions.close_all(reason);
        let held = state.held_lines.end_all();
        state.closed = true;
        for job in state.pending.drain(..) {
            match job {
                Job::Direct(_, Some(awaiter)) => {
                    awaiter.answer(Err(LaneError::Closed));
                }
                Job::Stats(_, awaiter) => {
                    awaiter.answer(Err(LaneError::Closed));
                }
                Job::Direct(_, None) | Job::Batch(_) | Job::Wake => {}
            }
        }
        state.wake_queued = false;
        self.shared.changed.notify_all();
        drop(state);
        // Outside the lock: the record goes through the target.
        for (session, line) in &held {
            self.shared.target.warn_session(*session, line);
        }
    }

    /// The sessions whose view heard `open` and not `close` when the lane
    /// closed, including an open that returned `Ok` after it closed. Read
    /// once no call runs any more, so a running open or close has settled.
    pub fn take_owed_closes(&self) -> Vec<SessionId> {
        self.shared.lock().sessions.take_owed_closes()
    }

    /// What the lane drives.
    pub fn target(&self) -> &Arc<T> {
        &self.shared.target
    }

    /// Whether the lane was closed: it takes nothing any more.
    pub fn is_closed(&self) -> bool {
        self.shared.lock().closed
    }

    /// How many jobs wait in the queue.
    #[cfg(test)]
    pub fn wait_pending(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut state = self.shared.lock();
        while state.pending.len() < count {
            let left = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("{count} jobs should have queued"));
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .expect("the lane lock is never poisoned")
                .0;
        }
    }

    /// Waits until no call runs. `false` when `timeout` passed first.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.lock();
        while state.draining {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .expect("the lane lock is never poisoned")
                .0;
        }
        true
    }
}

/// One turn of the drain: a job of the gadget scope or a session's work.
enum Turn<T: LaneTarget> {
    Gadget(Job<T>),
    Session(SessionId, SessionWork),
}

/// The launcher reaches the gadget's sessions through its lane. Each call
/// changes the session table and returns; the drain runs the guest calls.
impl<T: LaneTarget> ViewSessions for GadgetLane<T> {
    fn open(&self, request: OpenView, sink: ViewSink) -> Result<SessionId, OpenRefused> {
        let mut state = self.shared.lock();
        if state.closed {
            return Err(OpenRefused::Closed);
        }
        let id = SessionId(self.shared.session_ids.fetch_add(1, Ordering::SeqCst) + 1);
        state.sessions.open(id, request, sink)?;
        self.shared.changed.notify_all();
        self.shared.start_drain(&mut state);
        Ok(id)
    }

    fn send(&self, session: SessionId, event: UiEvent, stamp: Option<Stamp>) -> Option<u64> {
        let mut state = self.shared.lock();
        if state.closed {
            return None;
        }
        let seq = state.sessions.send(session, event, stamp)?;
        self.shared.changed.notify_all();
        self.shared.start_drain(&mut state);
        Some(seq)
    }

    fn close(&self, session: SessionId) {
        let mut state = self.shared.lock();
        state.sessions.close(session);
        self.shared.tell_target_of_marks(&mut state);
        self.shared.changed.notify_all();
        self.shared.start_drain(&mut state);
    }

    fn activate(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        slot: torchsnap_ui_kit::Slot,
        stamp: Stamp,
    ) -> Option<Activated> {
        let mut state = self.shared.lock();
        if state.closed {
            return None;
        }
        let activated = state.sessions.activate(session, version, path, slot, stamp);
        if activated.is_some() {
            self.shared.changed.notify_all();
            self.shared.start_drain(&mut state);
            return activated;
        }
        // The record goes through the target, which may reach the lane
        // again, so the lock is let go first.
        drop(state);
        // The launcher activated what the host no longer holds, as the
        // entry store drops a stale entry.
        self.shared.target.debug(&format!(
            "dropped an activation of {path} in version {version} of a session"
        ));
        None
    }

    fn dismiss(&self, session: SessionId, version: u64, path: &str, stamp: Stamp) -> Option<u64> {
        let mut state = self.shared.lock();
        if state.closed {
            return None;
        }
        let seq = state.sessions.dismiss(session, version, path, stamp);
        if seq.is_some() {
            self.shared.changed.notify_all();
            self.shared.start_drain(&mut state);
        }
        seq
    }

    fn want_excerpt(&self, session: SessionId, excerpt: CollectionExcerpt) {
        let mut state = self.shared.lock();
        if state.closed {
            return;
        }
        if state.sessions.want_excerpt(session, excerpt) {
            self.shared.changed.notify_all();
            self.shared.start_drain(&mut state);
        }
    }

    fn open_link(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        index: usize,
        _stamp: Stamp,
    ) -> Result<ValidLink, LinkRefused> {
        let link = {
            let state = self.shared.lock();
            if state.closed {
                return Err(LinkRefused::NotOpen);
            }
            state.sessions.link(session, version, path, index)?
        };
        // The open asks the system and may take a while; the launcher's
        // thread and the lane's lock wait for none of it.
        self.shared.target.open_link(&link)?;
        Ok(link)
    }

    fn report_painted(&self, session: SessionId, version: u64) {
        let mut state = self.shared.lock();
        if state.sessions.report_painted(session, version) && !state.closed {
            self.shared.changed.notify_all();
            self.shared.start_drain(&mut state);
        }
    }
}

impl<T: LaneTarget> State<T> {
    /// Whose call runs next. The gadget scope and the sessions alternate,
    /// and the sessions take turns among themselves in id order, so a busy
    /// session can starve neither the gadget scope nor another session.
    fn next_turn(&mut self) -> Option<Turn<T>> {
        let gadget_has_work = !self.pending.is_empty();
        let session = if gadget_has_work && !self.last_was_gadget {
            None
        } else {
            self.sessions.next_with_work(self.last_session).or_else(|| {
                self.last_session
                    .and_then(|last| self.sessions.first_with_work_upto(last))
            })
        };
        if let Some(id) = session {
            let work = self.sessions.take_work(id)?;
            self.last_session = Some(id);
            self.last_was_gadget = false;
            return Some(Turn::Session(id, work));
        }
        let job = self.pending.pop_front()?;
        self.last_was_gadget = true;
        Some(Turn::Gadget(job))
    }

    /// Queues an event that may share a call with its neighbours.
    fn merge(&mut self, queued: Queued) {
        if let Some(Job::Batch(events)) = self.pending.back_mut() {
            merge_into(events, queued);
        } else {
            self.pending.push_back(Job::Batch(vec![queued]));
        }
    }

    fn push_wake(&mut self) {
        if !self.wake_queued {
            self.wake_queued = true;
            self.pending.push_back(Job::Wake);
        }
    }
}

/// Adds `queued` to a batch. A tick or a setting change replaces an earlier
/// one with the same key in place, unless a completion sits between them:
/// what the gadget did on that completion may depend on the earlier value.
fn merge_into(events: &mut Vec<Queued>, queued: Queued) {
    let same_key = |existing: &Event| match (&queued.event, existing) {
        (Event::Tick(new), Event::Tick(old)) => new == old,
        (Event::Setting { key: new, .. }, Event::Setting { key: old, .. }) => new == old,
        _ => false,
    };
    if matches!(queued.event, Event::Tick(_) | Event::Setting { .. }) {
        for existing in events.iter_mut().rev() {
            if matches!(existing.event, Event::Completed(_)) {
                break;
            }
            if same_key(&existing.event) {
                *existing = queued;
                return;
            }
        }
    }
    events.push(queued);
}

/// The two halves of a call that is waited for.
fn awaiter<R>() -> (Awaiter<R>, Waiting<R>) {
    let state = Arc::new(AtomicU8::new(PENDING));
    let (started, started_rx) = channel();
    let (reply, reply_rx) = channel();
    (
        Awaiter {
            state: Arc::clone(&state),
            started,
            reply,
        },
        Waiting {
            state,
            started: started_rx,
            reply: reply_rx,
        },
    )
}

impl<R> Awaiter<R> {
    /// Claims the job. `false` when the caller gave up before it started.
    fn start(&self) -> bool {
        let claimed = self
            .state
            .compare_exchange(PENDING, STARTED, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if claimed {
            torchsnap_base::best_effort::discard(
                self.started.send(()),
                "the caller may have given up",
            );
        }
        claimed
    }

    /// Hands the answer over. Gives it back when nobody waits for it any
    /// more. For a started job the state decides between the lane and a
    /// caller that times out at the same moment: whoever moves it off
    /// `STARTED` first has the answer, so it is never lost between them.
    fn answer(self, result: Result<R, LaneError>) -> Option<Result<R, LaneError>> {
        match self
            .state
            .compare_exchange(STARTED, ANSWERED, Ordering::SeqCst, Ordering::SeqCst)
        {
            // The caller now waits for this answer until it arrives.
            Ok(_) => {
                torchsnap_base::best_effort::discard(
                    self.reply.send(result),
                    "only a caller whose thread ended drops the receiver",
                );
                None
            }
            Err(ABANDONED) => Some(result),
            // A job `close` turned away before it started: its caller may
            // still be waiting for the start.
            Err(_) => self.reply.send(result).err().map(|unsent| unsent.0),
        }
    }
}

struct Waiting<R> {
    state: Arc<AtomicU8>,
    started: std::sync::mpsc::Receiver<()>,
    reply: std::sync::mpsc::Receiver<Result<R, LaneError>>,
}

impl<R> Waiting<R> {
    fn wait(self, config: &LaneConfig, answer_wait: Duration) -> Result<R, LaneError> {
        self.wait_with(config, answer_wait, || {})
    }

    /// [`Waiting::wait`] with `before_abandon` run once the wait for the
    /// answer timed out and before the caller gives the call up, which is
    /// the moment the lane's answer can still race the caller's exit.
    fn wait_with(
        self,
        config: &LaneConfig,
        answer_wait: Duration,
        before_abandon: impl FnOnce(),
    ) -> Result<R, LaneError> {
        // A disconnected channel means the job was answered without
        // starting (`close`), and the answer is waiting.
        if self.started.recv_timeout(config.start_wait) == Err(RecvTimeoutError::Timeout)
            && self
                .state
                .compare_exchange(PENDING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            return Err(LaneError::NotStarted);
        }
        // Started, or turned away by `close`, which answers at once.
        match self.reply.recv_timeout(answer_wait + config.answer_margin) {
            Ok(result) => result,
            // The job dropped its half of the channel without answering:
            // host code panicked after the guest call, in settling.
            Err(RecvTimeoutError::Disconnected) => Err(LaneError::Panicked),
            Err(RecvTimeoutError::Timeout) => {
                before_abandon();
                if self
                    .state
                    .compare_exchange(STARTED, ABANDONED, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
                {
                    return Err(LaneError::NoAnswer);
                }
                // The lane took the answer to this caller just now.
                self.reply.recv().unwrap_or(Err(LaneError::Panicked))
            }
        }
    }
}

impl<T: LaneTarget> Shared<T> {
    /// What follows a call: a run of self-wakes ends, or goes on after the
    /// floor.
    fn after(self: &Arc<Self>, wake: bool) {
        let runaway = {
            let mut state = self.lock();
            if !wake {
                state.consecutive_wakes = 0;
                return;
            }
            state.consecutive_wakes += 1;
            let runaway = state.consecutive_wakes == RUNAWAY_WAKES;
            self.arm_gadget_floor(&mut state);
            runaway
        };
        if runaway {
            self.target.warn(&format!(
                "the gadget asked to be called again {RUNAWAY_WAKES} times in a row"
            ));
        }
    }

    /// A call of the gadget scope runs once the floor has passed, unless
    /// one waits for it already.
    fn arm_gadget_floor(self: &Arc<Self>, state: &mut State<T>) {
        if state.wake_timed || state.closed {
            return;
        }
        state.wake_timed = true;
        let shared = Arc::clone(self);
        self.timers.after(
            self.config.wake_floor,
            Box::new(move || {
                shared.lock().wake_timed = false;
                shared.push(State::push_wake);
            }),
        );
    }

    /// A call of a session woke tasks of the gadget scope, or closing a
    /// session may have. The first eight such wakes since the last call that
    /// carried an event run at once; the others wait for the floor, so two
    /// owners that wake each other with no request between them cannot keep
    /// the lane busy. Returns the record the 200th one writes.
    fn wake_gadget_across(self: &Arc<Self>, state: &mut State<T>) -> Option<String> {
        let warning = count_cross_wake(state);
        if state.cross_wakes <= IMMEDIATE_CROSS_WAKES {
            state.push_wake();
        } else {
            self.arm_gadget_floor(state);
        }
        warning
    }

    /// Tasks of session `id` were woken, by another owner or, when `own`,
    /// by the session's own call that left tasks ready. Another owner's
    /// wake counts as in [`Self::wake_gadget_across`]; a session's wake of
    /// itself always waits for the floor, since only it spins.
    fn wake_session(
        self: &Arc<Self>,
        state: &mut State<T>,
        id: SessionId,
        own: bool,
    ) -> Option<String> {
        if !state.sessions.is_open(id) {
            return None;
        }
        let warning = if own { None } else { count_cross_wake(state) };
        if !own && state.cross_wakes <= IMMEDIATE_CROSS_WAKES {
            state.sessions.mark_woken(id);
        } else if state.sessions.arm_wake_timer(id) {
            let shared = Arc::clone(self);
            // The handle is not kept: a timer that fires after the session
            // or the lane ended finds nothing to do.
            let _timer = self.timers.after(
                self.config.wake_floor,
                Box::new(move || {
                    let mut state = shared.lock();
                    if !state.closed && state.sessions.wake_timer_fired(id) {
                        shared.changed.notify_all();
                        shared.start_drain(&mut state);
                    }
                }),
            );
        }
        warning
    }

    /// A timer of session `id` fired: its view hears a `tick`. `false` when
    /// the session or the lane closed, which ends the timer.
    fn tick_session(self: &Arc<Self>, id: SessionId, key: &str) -> bool {
        let mut state = self.lock();
        if state.closed {
            return false;
        }
        let queued = state
            .sessions
            .send(id, UiEvent::Tick(key.to_owned()), None)
            .is_some();
        if queued {
            self.changed.notify_all();
            self.start_drain(&mut state);
        }
        queued
    }

    /// Release the held `notify` messages once the hold after the last view
    /// call passed: after the running call ends, or when the rest of the
    /// hold is over.
    fn arm_release(self: &Arc<Self>, state: &mut State<T>, now: Instant) {
        if state.ui_call_running {
            state.release_after_call = true;
            return;
        }
        if state.release_armed {
            return;
        }
        let passed = state
            .ui_call_ended
            .map_or(NOTIFY_DELAY, |ended| now.saturating_duration_since(ended));
        state.release_armed = true;
        let shared = Arc::clone(self);
        // The handle is not kept: a release that fires on a closed lane
        // finds nothing to do.
        let _release = self.timers.after(
            NOTIFY_DELAY.saturating_sub(passed),
            Box::new(move || shared.release_held()),
        );
    }

    fn release_held(self: &Arc<Self>) {
        let mut state = self.lock();
        state.release_armed = false;
        if state.closed {
            return;
        }
        let now = self.clock.now();
        let holding = state.ui_call_running
            || state
                .ui_call_ended
                .is_some_and(|ended| now.saturating_duration_since(ended) < NOTIFY_DELAY);
        // A view call ran since the release was armed: the hold starts over.
        if holding {
            self.arm_release(&mut state, now);
            return;
        }
        if state.sessions.release_held() {
            self.changed.notify_all();
            self.start_drain(&mut state);
        }
    }

    /// A session's turn on the drain is over. A view call that ran starts the
    /// hold of the `notify` messages; one that did not leaves it as it was.
    /// A message that arrived during the turn waits for its end.
    fn end_turn(self: &Arc<Self>, state: &mut State<T>, ran_a_view_call: bool) {
        let now = self.clock.now();
        state.ui_call_running = false;
        if ran_a_view_call {
            state.ui_call_ended = Some(now);
        }
        if std::mem::take(&mut state.release_after_call) {
            self.arm_release(state, now);
        }
    }

    /// Tells the target of the sessions that ended or left the table since
    /// the last time. Under the state lock, so the order of the marks is the
    /// order of the sessions' phases: the target takes the table's lock and
    /// no other.
    fn tell_target_of_marks(&self, state: &mut State<T>) {
        for mark in state.sessions.take_marks() {
            match mark {
                Mark::Closed(id) => self.target.session_closed(id),
                Mark::Forgotten(id) => self.target.session_forgotten(id),
            }
        }
    }

    /// The state lock. Nothing panics while it is held, so it is never
    /// poisoned.
    fn lock(&self) -> std::sync::MutexGuard<'_, State<T>> {
        self.state.lock().expect("the lane lock is never poisoned")
    }

    /// Applies `queue` to the state and makes sure a drain runs. `false`
    /// when the lane is closed and nothing was queued.
    fn push(self: &Arc<Self>, queue: impl FnOnce(&mut State<T>)) -> bool {
        let mut state = self.lock();
        if state.closed {
            return false;
        }
        queue(&mut state);
        self.changed.notify_all();
        self.start_drain(&mut state);
        true
    }

    /// Starts the drain thread when there is work, none runs and the lane
    /// is open for business.
    fn start_drain(self: &Arc<Self>, state: &mut State<T>) {
        let idle = state.pending.is_empty() && state.sessions.next_with_work(None).is_none();
        if state.draining || !state.opened || state.closed || idle {
            return;
        }
        state.draining = true;
        let shared = Arc::clone(self);
        torchsnap_base::runtime::spawn_blocking(move || shared.drain());
    }

    /// Runs the queue to its end. One thread at a time.
    fn drain(self: &Arc<Self>) {
        loop {
            let turn = {
                let mut state = self.lock();
                let next = if state.closed {
                    None
                } else {
                    state.next_turn()
                };
                let Some(turn) = next else {
                    state.draining = false;
                    self.changed.notify_all();
                    return;
                };
                if matches!(turn, Turn::Gadget(Job::Wake)) {
                    state.wake_queued = false;
                }
                state.ui_call_running = matches!(turn, Turn::Session(..));
                turn
            };
            let ran = match turn {
                Turn::Gadget(job) => catch_unwind(AssertUnwindSafe(|| self.run(job))),
                Turn::Session(id, work) => {
                    catch_unwind(AssertUnwindSafe(|| self.run_session(id, work)))
                }
            };
            if ran.is_err() {
                self.target
                    .warn("a lane job of the gadget panicked in host code");
            }
        }
    }

    /// One call of a view session, and what its answer becomes. The guest
    /// call runs without the lock; the decision about its answer and the
    /// message to the launcher happen under it.
    fn run_session(self: &Arc<Self>, id: SessionId, mut work: SessionWork) {
        // A completion whose request was cancelled meanwhile is not told. A
        // batch of nothing else asks for no call: the view has nothing to
        // hear, and no excerpt or image wants one either.
        if let SessionWork::Update {
            events,
            host,
            ask,
            woke,
        } = &mut work
        {
            let before = events.len();
            events.retain(|queued| match queued.event {
                QueuedEvent::Completed(request) => self.target.deliver(request),
                QueuedEvent::Ui(_) | QueuedEvent::TaskDone(_) => true,
            });
            if before > 0
                && events.is_empty()
                && !*woke
                && ask.is_none()
                && host.images_missing.is_empty()
            {
                let mut state = self.lock();
                self.end_turn(&mut state, false);
                self.changed.notify_all();
                return;
            }
        }
        let carried_an_event =
            matches!(&work, SessionWork::Update { events, .. } if !events.is_empty());
        let wants_gadget_call = matches!(work, SessionWork::Close) && self.target.after_close();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            torchsnap_base::panics::recovering(|| match &work {
                SessionWork::Open(request) => Some(self.target.open_session(id, request)),
                SessionWork::Update { events, host, .. } => {
                    Some(self.target.update_session(id, events, host))
                }
                SessionWork::Close => {
                    self.target.close_session(id);
                    None
                }
            })
        }))
        .map_err(|_panic| ());
        self.target.end_call();
        // The finish consumes the outcome; the gadget-wide effects it
        // yields are written about under the operation of this call.
        let call_op = outcome
            .as_ref()
            .ok()
            .and_then(|outcome| outcome.as_ref()?.op);
        let mut state = self.lock();
        let now = self.clock.now();
        self.end_turn(&mut state, true);
        let closed = state.closed;
        let mut finished = state.sessions.finish(id, &work, outcome, closed);
        self.tell_target_of_marks(&mut state);
        let gadget_effects = std::mem::take(&mut finished.gadget_effects);
        // What the session's own call and the lines it held back are about
        // that session. The wakes are about the gadget's calls as a whole.
        let mut warnings: Vec<Warning> = std::mem::take(&mut finished.warnings)
            .into_iter()
            .map(|text| Warning::of_session(id, text))
            .collect();
        if !closed {
            if carried_an_event {
                state.cross_wakes = 0;
            }
            // What the call woke is applied also when its session closed
            // meanwhile and the rest of its result is discarded.
            if finished.wake || wants_gadget_call {
                warnings.extend(self.wake_gadget_across(&mut state).map(Warning::of_gadget));
            }
            for woken in std::mem::take(&mut finished.wake_sessions) {
                warnings.extend(
                    self.wake_session(&mut state, woken, woken == id)
                        .map(Warning::of_gadget),
                );
            }
        }
        if let Some((sink, mut message)) = finished.message {
            if let Some(held) =
                sessions::limit_lines(&self.notes, &mut state.held_lines, now, &mut message)
            {
                warnings.push(Warning::of_session(id, held));
            }
            torchsnap_base::best_effort::discard(
                sink.send(message),
                "the launcher may have dropped its receiver",
            );
        }
        if !state.sessions.has(id)
            && let Some(held) = state.held_lines.end(id)
        {
            warnings.push(Warning::of_session(id, held));
        }
        self.changed.notify_all();
        drop(state);
        // Outside the lock: honouring an effect calls into the host.
        for warning in &warnings {
            warning.tell(&*self.target);
        }
        if !gadget_effects.is_empty() {
            self.target.honour_view_effects(call_op, gadget_effects);
        }
    }

    fn run(self: &Arc<Self>, job: Job<T>) {
        match job {
            Job::Batch(events) => {
                self.call(events, None, false);
            }
            Job::Wake => {
                self.call(Vec::new(), None, true);
            }
            Job::Direct(queued, awaiter) => {
                if awaiter.as_ref().is_some_and(|awaiter| !awaiter.start()) {
                    return;
                }
                self.call(vec![queued], awaiter, false);
            }
            Job::Stats(item, awaiter) => {
                if !awaiter.start() {
                    return;
                }
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    torchsnap_base::panics::recovering(|| self.target.stats(&item))
                }));
                self.target.end_call();
                let result = match outcome {
                    Ok(Ok(stats)) => Ok(stats),
                    Ok(Err(message)) => Err(LaneError::Failed(message)),
                    Err(_) => Err(LaneError::Panicked),
                };
                if awaiter.answer(result).is_some() {
                    self.target
                        .debug("a stats caller gave up before the answer");
                }
            }
        }
    }

    /// The views subscribed to a setting that changed in `events` hear it.
    fn tell_sessions_settings(self: &Arc<Self>, events: &[Queued]) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        let mut told = false;
        for queued in events {
            if let Event::Setting { key, value } = &queued.event {
                told |= state.sessions.setting_changed(key, value);
            }
        }
        if told {
            self.changed.notify_all();
            self.start_drain(&mut state);
        }
    }

    /// One guest call, its settling, the wake it may ask for and the answer
    /// to a waiting caller.
    fn call(
        self: &Arc<Self>,
        events: Vec<Queued>,
        awaiter: Option<Awaiter<T::Update>>,
        without_events: bool,
    ) {
        // A completion whose request was cancelled meanwhile is not told.
        let events: Vec<Queued> = events
            .into_iter()
            .filter(|queued| match queued.event {
                Event::Completed(id) => self.target.deliver(id),
                _ => true,
            })
            .collect();
        if events.is_empty() && !without_events {
            return;
        }

        let started = self.clock.now();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            torchsnap_base::panics::recovering(|| self.target.update(&events))
        }));
        self.target.end_call();

        let Called { result, op } = match outcome {
            Ok(called) => called,
            Err(_) => {
                if let Some(awaiter) = awaiter {
                    awaiter.answer(Err(LaneError::Panicked));
                }
                return;
            }
        };
        // A gadget that was turned off while the call ran has nobody to
        // carry out its effects, and settling would arm timers again. The
        // lock is not held across `settle`: honouring an effect may call
        // back into the host.
        if self.lock().closed {
            if let Some(awaiter) = awaiter {
                awaiter.answer(Err(LaneError::Closed));
            }
            return;
        }
        self.target.settle(&events, op, &result);
        self.after(result.as_ref().is_ok_and(T::wants_wake));
        let woken: Vec<SessionId> = result
            .as_ref()
            .map(|update| T::woken(update).into_iter().take(MAX_WOKEN).collect())
            .unwrap_or_default();
        if !events.is_empty() || !woken.is_empty() {
            let mut warnings = Vec::new();
            {
                let mut state = self.lock();
                if !state.closed {
                    if !events.is_empty() {
                        state.cross_wakes = 0;
                    }
                    for session in woken {
                        warnings.extend(self.wake_session(&mut state, session, false));
                    }
                    self.changed.notify_all();
                }
            }
            for line in &warnings {
                self.target.warn(line);
            }
        }
        // The gadget scope took its setting changes, so a view that reads
        // the value from the gadget finds the new one.
        self.tell_sessions_settings(&events);

        if let Some(awaiter) = awaiter {
            let answer = result.map_err(LaneError::Failed);
            // The caller gave up waiting, and the call went on. Its answer
            // goes to the target, which carries out what a background call
            // may still do.
            let late = match awaiter.answer(answer) {
                Some(Ok(update)) => Ok(update),
                Some(Err(LaneError::Failed(message))) => Err(message),
                Some(Err(_)) | None => return,
            };
            let took = self.clock.now().saturating_duration_since(started);
            self.target.settle_late(&events, op, late, took);
        }
    }
}

#[cfg(test)]
#[path = "lane_tests.rs"]
mod tests;
