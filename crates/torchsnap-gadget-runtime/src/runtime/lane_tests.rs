// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use super::*;
use crate::runtime::clock::FakeClock;
use torchsnap_gadget_services::host_api::views::{
    QueuedEvent, SessionReply, TreeReply, ViewMessage,
};

const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// What the fake target answers every call with: the events it got.
#[derive(Debug, PartialEq)]
struct Echo {
    events: Vec<Event>,
    wake: bool,
    woken: Vec<SessionId>,
}

/// A call the test holds inside the target until it lets it go.
struct Hold {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Vec<Event>>>,
    calls_changed: Condvar,
    settled: Mutex<Vec<Vec<Event>>>,
    gone: Mutex<HashSet<RequestId>>,
    hold: Mutex<Option<Hold>>,
    /// The markdown links the lane asked the target to open.
    opened_links: Mutex<Vec<String>>,
    panic_on: Mutex<Option<Event>>,
    panic_in_settle_on: Mutex<Option<Event>>,
    /// The event whose update the target answers with an error.
    fail_on: Mutex<Option<Event>>,
    /// Whether the next stats call panics.
    panic_in_stats: AtomicBool,
    /// Runs in each `settle`, as a target whose settling reaches the
    /// lane would.
    on_settle: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// How many updates had run when each stats call ran.
    stats_after_updates: Mutex<Vec<usize>>,
    wakes_to_ask: AtomicUsize,
    warns: Mutex<Vec<String>>,
    /// The warnings of `warns` that were about a session, with its id.
    session_warns: Mutex<Vec<(SessionId, String)>>,
    debugs: Mutex<Vec<String>>,
    /// Runs in each `debug`, as a target that writes its record
    /// through the lane would.
    on_debug: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// Every call of the gadget scope and the sessions, in the order
    /// they ran: `gadget`, `open:<id>`, `update:<id>`, `close:<id>`.
    order: Mutex<Vec<String>>,
    order_changed: Condvar,
    /// The events and resend flag of each session update, in order.
    session_updates: Mutex<Vec<(SessionId, Vec<UiEvent>, HostView)>>,
    /// What the next session calls answer, oldest first; an empty
    /// queue answers an unchanged tree.
    session_replies: Mutex<VecDeque<SessionOutcome>>,
    panic_on_session: AtomicBool,
    /// The gadget-wide effects of view calls.
    honoured_view: Mutex<Vec<torchsnap_gadget_ui::Effect>>,
    /// The operation each `honour_view_effects` call named.
    honoured_view_ops: Mutex<Vec<Option<OpId>>>,
    /// The answers that came after their caller gave up, with their
    /// events.
    late: Mutex<Vec<LateAnswer>>,
    /// `closed:<id>` and `forgotten:<id>`, as the lane told the target.
    marks: Mutex<Vec<String>>,
    /// The sessions the next gadget-scope call says it woke.
    sessions_to_wake: Mutex<Vec<SessionId>>,
    /// What `after_close` answers.
    after_close: AtomicBool,
    /// The events of each session update, the host's own among them.
    session_batches: Mutex<Vec<Vec<QueuedEvent>>>,
    /// The completions the lane left to the target.
    dropped_completions: Mutex<Vec<RequestId>>,
    /// Runs in each `deliver`, as a target that asks the lane for
    /// something while it looks at a completion would.
    on_deliver: Mutex<Option<Box<dyn Fn() + Send>>>,
}

/// The events of a call whose caller gave up, and its answer.
type LateAnswer = (Vec<Event>, Result<Echo, String>);

impl Fake {
    /// The next call blocks inside the target. Returns the signal that
    /// it is inside and the key that lets it go.
    fn hold_next_call(&self) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered, entered_rx) = mpsc::channel();
        let (release_tx, release) = mpsc::channel();
        *self.hold.lock().unwrap() = Some(Hold { entered, release });
        (entered_rx, release_tx)
    }

    fn wait_for_calls(&self, count: usize) -> Vec<Vec<Event>> {
        let mut calls = self.calls.lock().unwrap();
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while calls.len() < count {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("the calls should have happened");
            calls = self.calls_changed.wait_timeout(calls, left).unwrap().0;
        }
        calls.clone()
    }

    fn calls_so_far(&self) -> Vec<Vec<Event>> {
        self.calls.lock().unwrap().clone()
    }

    fn note(&self, call: String) {
        self.order.lock().unwrap().push(call);
        self.order_changed.notify_all();
    }

    fn wait_order(&self, count: usize) -> Vec<String> {
        let mut order = self.order.lock().unwrap();
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while order.len() < count {
            let left = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("{count} calls should have run: {order:?}"));
            order = self.order_changed.wait_timeout(order, left).unwrap().0;
        }
        order.clone()
    }

    fn order_so_far(&self) -> Vec<String> {
        self.order.lock().unwrap().clone()
    }

    fn answer_sessions_with(&self, outcome: SessionOutcome) {
        self.session_replies.lock().unwrap().push_back(outcome);
    }

    /// A session call: held when the test asked, then answered.
    fn session_call(&self, call: String) -> SessionOutcome {
        if let Some(hold) = self.hold.lock().unwrap().take() {
            hold.entered.send(()).unwrap();
            hold.release
                .recv_timeout(WAIT_TIMEOUT)
                .expect("the test lets go");
        }
        if self.panic_on_session.swap(false, Ordering::SeqCst) {
            panic!("the target panics in {call}");
        }
        self.note(call);
        self.session_replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(same)
    }
}

/// An answer with an unchanged tree.
fn same() -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

impl LaneTarget for Fake {
    type Update = Echo;
    type Stats = String;

    fn update(&self, events: &[Queued]) -> Called<Echo> {
        let events: Vec<Event> = events.iter().map(|q| q.event.clone()).collect();
        if let Some(hold) = self.hold.lock().unwrap().take() {
            hold.entered.send(()).unwrap();
            hold.release
                .recv_timeout(WAIT_TIMEOUT)
                .expect("the test lets go");
        }
        let trigger = self.panic_on.lock().unwrap().clone();
        if let Some(trigger) = trigger
            && events.contains(&trigger)
        {
            panic!("the target panics on {trigger:?}");
        }
        let wake = self
            .wakes_to_ask
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        let mut calls = self.calls.lock().unwrap();
        calls.push(events.clone());
        self.calls_changed.notify_all();
        drop(calls);
        self.note(match events.as_slice() {
            [Event::Action(command)] => format!("gadget:{command}"),
            _ => "gadget".to_owned(),
        });
        let woken = std::mem::take(&mut *self.sessions_to_wake.lock().unwrap());
        let failing = self.fail_on.lock().unwrap().clone();
        if let Some(trigger) = failing
            && events.contains(&trigger)
        {
            return Called::from(Err(format!("the target fails on {trigger:?}")));
        }
        Called::from(Ok(Echo {
            events,
            wake,
            woken,
        }))
    }

    fn open_session(&self, id: SessionId, _request: &OpenView) -> SessionOutcome {
        self.session_call(format!("open:{}", id.0))
    }

    fn update_session(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> SessionOutcome {
        self.session_batches
            .lock()
            .unwrap()
            .push(events.iter().map(|queued| queued.event.clone()).collect());
        self.session_updates.lock().unwrap().push((
            id,
            events
                .iter()
                .filter_map(|queued| queued.event.clone().into_ui())
                .collect(),
            host.clone(),
        ));
        self.session_call(format!("update:{}", id.0))
    }

    fn close_session(&self, id: SessionId) {
        let _ = self.session_call(format!("close:{}", id.0));
    }

    fn session_closed(&self, id: SessionId) {
        self.marks.lock().unwrap().push(format!("closed:{}", id.0));
    }

    fn session_forgotten(&self, id: SessionId) {
        self.marks
            .lock()
            .unwrap()
            .push(format!("forgotten:{}", id.0));
    }

    fn open_link(&self, link: &ValidLink) -> Result<(), LinkRefused> {
        self.opened_links
            .lock()
            .unwrap()
            .push(link.url().to_owned());
        Ok(())
    }

    fn honour_view_effects(&self, op: Option<OpId>, effects: Vec<torchsnap_gadget_ui::Effect>) {
        self.honoured_view_ops.lock().unwrap().push(op);
        self.honoured_view.lock().unwrap().extend(effects);
    }

    fn stats(&self, item: &str) -> Result<String, String> {
        if let Some(hold) = self.hold.lock().unwrap().take() {
            hold.entered.send(()).unwrap();
            hold.release
                .recv_timeout(WAIT_TIMEOUT)
                .expect("the test lets go");
        }
        if self.panic_in_stats.swap(false, Ordering::SeqCst) {
            panic!("the target panics in stats of {item}");
        }
        let updates = self.calls.lock().unwrap().len();
        self.stats_after_updates.lock().unwrap().push(updates);
        Ok(format!("stats of {item}"))
    }

    fn wants_wake(update: &Echo) -> bool {
        update.wake
    }

    fn woken(update: &Echo) -> Vec<SessionId> {
        update.woken.clone()
    }

    fn after_close(&self) -> bool {
        self.after_close.load(Ordering::SeqCst)
    }

    fn settle_late(
        &self,
        events: &[Queued],
        _op: Option<OpId>,
        result: Result<Echo, String>,
        _took: Duration,
    ) {
        let events = events.iter().map(|queued| queued.event.clone()).collect();
        self.late.lock().unwrap().push((events, result));
    }

    fn settle(&self, events: &[Queued], _op: Option<OpId>, _result: &Result<Echo, String>) {
        if let Some(hook) = &*self.on_settle.lock().unwrap() {
            hook();
        }
        let trigger = self.panic_in_settle_on.lock().unwrap().clone();
        if let Some(trigger) = trigger
            && events.iter().any(|queued| queued.event == trigger)
        {
            panic!("settle panics on {trigger:?}");
        }
        self.settled
            .lock()
            .unwrap()
            .push(events.iter().map(|q| q.event.clone()).collect());
    }

    fn deliver(&self, id: RequestId) -> bool {
        if let Some(hook) = &*self.on_deliver.lock().unwrap() {
            hook();
        }
        !self.gone.lock().unwrap().contains(&id)
    }

    fn drop_completion(&self, request: RequestId) {
        self.dropped_completions.lock().unwrap().push(request);
    }

    fn warn(&self, message: &str) {
        self.warns.lock().unwrap().push(message.to_owned());
    }

    fn warn_session(&self, session: SessionId, message: &str) {
        self.warn(message);
        self.session_warns
            .lock()
            .unwrap()
            .push((session, message.to_owned()));
    }

    fn debug(&self, message: &str) {
        self.debugs.lock().unwrap().push(message.to_owned());
        if let Some(hook) = &*self.on_debug.lock().unwrap() {
            hook();
        }
    }
}

type TimerJob = Box<dyn FnOnce() + Send>;

/// Timers the test fires by hand.
#[derive(Default)]
struct ManualTimers {
    jobs: Mutex<Vec<(Duration, TimerJob)>>,
}

impl Timers for ManualTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        self.jobs.lock().unwrap().push((delay, job));
        TimerCancel::none()
    }
}

impl ManualTimers {
    fn delays(&self) -> Vec<Duration> {
        self.jobs.lock().unwrap().iter().map(|(d, _)| *d).collect()
    }

    fn fire_all(&self) {
        let jobs: Vec<_> = self.jobs.lock().unwrap().drain(..).collect();
        for (_, job) in jobs {
            job();
        }
    }
}

struct Rig {
    lane: Arc<GadgetLane<Fake>>,
    fake: Arc<Fake>,
    clock: Arc<FakeClock>,
    timers: Arc<ManualTimers>,
}

fn rig() -> Rig {
    rig_with(LaneConfig {
        start_wait: Duration::from_secs(5),
        answer_margin: Duration::from_secs(5),
        wake_floor: Duration::from_millis(50),
    })
}

fn rig_with(config: LaneConfig) -> Rig {
    let fake = Arc::new(Fake::default());
    let clock = FakeClock::new();
    let timers = Arc::new(ManualTimers::default());
    let lane = Arc::new(GadgetLane::new(
        Arc::clone(&fake),
        clock.clone(),
        timers.clone(),
        config,
    ));
    Rig {
        lane,
        fake,
        clock,
        timers,
    }
}

fn queued(event: Event) -> Queued {
    Queued { event, stamp: None }
}

fn held_rig() -> Rig {
    let fake = Arc::new(Fake::default());
    let clock = FakeClock::new();
    let timers = Arc::new(ManualTimers::default());
    let lane = Arc::new(GadgetLane::new_held(
        Arc::clone(&fake),
        clock.clone(),
        timers.clone(),
        LaneConfig::default(),
        Arc::default(),
    ));
    Rig {
        lane,
        fake,
        clock,
        timers,
    }
}

fn tick(key: &str) -> Event {
    Event::Tick(key.into())
}

fn setting(key: &str, value: &str) -> Event {
    Event::Setting {
        key: key.into(),
        value: value.into(),
    }
}

fn action(command: &str) -> Event {
    Event::Action(command.into())
}

/// Holds the lane inside a first call so everything queued next is
/// queued behind it. Returns the key that lets that call go.
fn hold_lane(rig: &Rig) -> mpsc::Sender<()> {
    let (entered, release) = rig.fake.hold_next_call();
    rig.lane.enqueue(queued(Event::Shortcut("hold".into())));
    entered
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the call is inside");
    release
}

fn stamp(clock: &FakeClock, value: u64) -> Stamp {
    Stamp {
        value,
        user_event_at: clock.now(),
    }
}

fn after_hold(calls: Vec<Vec<Event>>) -> Vec<Vec<Event>> {
    calls[1..].to_vec()
}

// ─── stamps of a call ────────────────────────────────

#[test]
fn the_stamp_of_a_call_is_the_newest_among_its_events() {
    let clock = FakeClock::new();
    let events = vec![
        Queued {
            event: tick("a"),
            stamp: None,
        },
        Queued {
            event: Event::Completed(1),
            stamp: Some(stamp(&clock, 3)),
        },
        Queued {
            event: Event::Completed(2),
            stamp: Some(stamp(&clock, 5)),
        },
        Queued {
            event: Event::Completed(3),
            stamp: Some(stamp(&clock, 4)),
        },
    ];

    assert_eq!(call_stamp(&events).map(|s| s.value), Some(5));
    assert_eq!(call_stamp(&events[..1]), None);
    assert_eq!(call_stamp(&[]), None);
}

// ─── coalescing ──────────────────────────────────────

#[test]
fn ticks_of_one_key_coalesce_in_place() {
    let rig = rig();
    let release = hold_lane(&rig);

    for key in ["x", "y", "x"] {
        rig.lane.enqueue(queued(tick(key)));
    }
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(calls, vec![vec![tick("x"), tick("y")]]);
}

#[test]
fn every_copy_keeps_its_own_event() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(Event::ClipboardChanged(1)));
    rig.lane.enqueue(queued(Event::ClipboardChanged(2)));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(
        calls,
        vec![vec![Event::ClipboardChanged(1), Event::ClipboardChanged(2)]]
    );
}

#[test]
fn a_tick_before_a_barrier_is_not_replaced_by_one_after() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(tick("x")));
    rig.lane.enqueue(queued(Event::Completed(1)));
    rig.lane.enqueue(queued(tick("x")));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(calls, vec![vec![tick("x"), Event::Completed(1), tick("x")]]);
}

#[test]
fn a_tick_after_a_direct_event_starts_a_new_batch() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(tick("x")));
    rig.lane.enqueue(queued(action("a")));
    rig.lane.enqueue(queued(tick("x")));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(4));
    assert_eq!(
        calls,
        vec![vec![tick("x")], vec![action("a")], vec![tick("x")]]
    );
}

#[test]
fn setting_changes_coalesce_per_key_keeping_the_newest_value() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(setting("k", "1")));
    rig.lane.enqueue(queued(setting("j", "2")));
    rig.lane.enqueue(queued(setting("k", "3")));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(calls, vec![vec![setting("k", "3"), setting("j", "2")]]);
}

// ─── batching ────────────────────────────────────────

#[test]
fn direct_events_run_alone_and_the_others_batch_between_them() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(action("one")));
    rig.lane.enqueue(queued(tick("a")));
    rig.lane.enqueue(queued(setting("k", "v")));
    rig.lane.enqueue(queued(Event::Completed(5)));
    rig.lane
        .enqueue(queued(Event::SettingsAction("item".into())));
    rig.lane.enqueue(queued(Event::Shortcut("s".into())));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(5));
    assert_eq!(
        calls,
        vec![
            vec![action("one")],
            vec![tick("a"), setting("k", "v"), Event::Completed(5)],
            vec![Event::SettingsAction("item".into())],
            vec![Event::Shortcut("s".into())],
        ]
    );
}

#[test]
fn events_inside_a_batch_keep_their_arrival_order() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(Event::Completed(2)));
    rig.lane.enqueue(queued(tick("b")));
    rig.lane.enqueue(queued(setting("k", "v")));
    rig.lane.enqueue(queued(Event::Completed(1)));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(
        calls,
        vec![vec![
            Event::Completed(2),
            tick("b"),
            setting("k", "v"),
            Event::Completed(1)
        ]]
    );
}

#[test]
fn a_completion_whose_request_is_gone_is_dropped() {
    let rig = rig();
    rig.fake.gone.lock().unwrap().insert(7);
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(Event::Completed(7)));
    rig.lane.enqueue(queued(Event::Completed(8)));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(calls, vec![vec![Event::Completed(8)]]);
}

#[test]
fn a_batch_of_only_gone_completions_makes_no_call() {
    let rig = rig();
    rig.fake.gone.lock().unwrap().insert(7);
    let release = hold_lane(&rig);
    rig.lane.enqueue(queued(Event::Completed(7)));
    rig.lane.enqueue(queued(action("after")));
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));

    assert_eq!(calls, vec![vec![action("after")]]);
}

// ─── awaiting ────────────────────────────────────────

#[test]
fn an_awaited_event_returns_the_result_of_its_own_call() {
    let rig = rig();
    let release = hold_lane(&rig);
    rig.lane.enqueue(queued(tick("noise")));
    let lane = Arc::clone(&rig.lane);
    let waiter = thread::spawn(move || lane.run_awaited(queued(action("mine")), WAIT_TIMEOUT));
    // The waiter's job queues behind the held call and the tick.
    release.send(()).unwrap();

    let echo = waiter.join().unwrap().expect("the call answers");

    assert_eq!(echo.events, vec![action("mine")]);
}

#[test]
fn the_target_settles_an_awaited_call_before_the_caller_gets_its_result() {
    let rig = rig();

    rig.lane
        .run_awaited(queued(action("mine")), WAIT_TIMEOUT)
        .expect("the call answers");

    assert_eq!(
        rig.fake.settled.lock().unwrap().clone(),
        vec![vec![action("mine")]]
    );
}

#[test]
fn stats_serialise_with_updates_and_return_their_own_answer() {
    let rig = rig();

    let stats = rig
        .lane
        .run_stats("item", WAIT_TIMEOUT)
        .expect("stats answer");

    assert_eq!(stats, "stats of item");
}

#[test]
fn an_awaiting_caller_gives_up_when_its_job_does_not_start_and_the_job_never_runs() {
    let rig = rig_with(LaneConfig {
        start_wait: Duration::from_millis(50),
        answer_margin: Duration::from_secs(5),
        wake_floor: Duration::from_millis(50),
    });
    let release = hold_lane(&rig);

    let result = rig.lane.run_awaited(queued(action("late")), WAIT_TIMEOUT);
    release.send(()).unwrap();
    rig.lane.enqueue(queued(action("marker")));

    assert_eq!(result.unwrap_err(), LaneError::NotStarted);
    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(calls, vec![vec![action("marker")]], "the abandoned job ran");
}

/// The configuration of a caller that waits 10 ms for the answer of a job
/// that already started.
fn quick_config() -> LaneConfig {
    LaneConfig {
        start_wait: Duration::from_secs(5),
        answer_margin: Duration::from_millis(10),
        wake_floor: Duration::from_millis(50),
    }
}

/// The answer that arrives between the caller's timeout and its giving
/// up is the caller's, and the lane is told nobody was left to hand it to.
#[test]
fn an_answer_that_races_the_callers_timeout_is_never_lost() {
    let (awaiter, waiting) = awaiter::<&str>();
    assert!(awaiter.start(), "the job starts");
    let mut handed_back = None;

    let result = waiting.wait_with(&quick_config(), Duration::from_millis(10), || {
        handed_back = Some(awaiter.answer(Ok("raced")));
    });

    assert_eq!(result, Ok("raced"));
    assert_eq!(handed_back, Some(None), "the answer reached the caller");
}

/// An answer that comes after the caller gave up is the lane's: it is
/// handed back to the target as a late answer.
#[test]
fn an_answer_that_comes_after_the_caller_gave_up_is_handed_back() {
    let (awaiter, waiting) = awaiter::<&str>();
    assert!(awaiter.start(), "the job starts");

    let result = waiting.wait_with(&quick_config(), Duration::from_millis(10), || {});

    assert_eq!(result, Err(LaneError::NoAnswer));
    assert_eq!(awaiter.answer(Ok("late")), Some(Ok("late")));
}

#[test]
fn an_awaiting_caller_gives_up_on_a_call_that_does_not_answer_in_time() {
    let rig = rig_with(LaneConfig {
        start_wait: Duration::from_secs(5),
        answer_margin: Duration::from_millis(50),
        wake_floor: Duration::from_millis(50),
    });
    let (entered, release) = rig.fake.hold_next_call();
    let lane = Arc::clone(&rig.lane);

    let waiter =
        thread::spawn(move || lane.run_awaited(queued(action("slow")), Duration::from_millis(10)));
    entered
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the call is inside");
    let result = waiter.join().unwrap();
    release.send(()).unwrap();

    assert_eq!(result.unwrap_err(), LaneError::NoAnswer);
    // The answer goes to the target after the call returned and found
    // nobody waiting; the lane is idle only once that is done.
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        *rig.fake.late.lock().unwrap(),
        [(
            vec![action("slow")],
            Ok(Echo {
                events: vec![action("slow")],
                wake: false,
                woken: Vec::new(),
            })
        )],
        "the late answer is handed to the target"
    );
}

// ─── panic, close ──────────────────────────────────

#[test]
fn a_panic_in_the_target_answers_the_caller_and_the_next_job_still_runs() {
    let rig = rig();
    *rig.fake.panic_on.lock().unwrap() = Some(action("boom"));

    let result = rig.lane.run_awaited(queued(action("boom")), WAIT_TIMEOUT);
    rig.lane.enqueue(queued(action("fine")));

    assert_eq!(result.unwrap_err(), LaneError::Panicked);
    assert_eq!(rig.fake.wait_for_calls(1), vec![vec![action("fine")]]);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
}

#[test]
fn a_panic_in_settle_answers_the_caller_as_a_panic_and_not_as_silence() {
    let rig = rig_with(LaneConfig {
        start_wait: Duration::from_secs(5),
        answer_margin: Duration::from_millis(50),
        wake_floor: Duration::from_millis(50),
    });
    *rig.fake.panic_in_settle_on.lock().unwrap() = Some(action("boom"));

    let result = rig
        .lane
        .run_awaited(queued(action("boom")), Duration::from_millis(10));

    assert_eq!(result.unwrap_err(), LaneError::Panicked);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
}

#[test]
fn close_answers_waiting_callers_and_the_target_is_not_called_again() {
    let rig = rig();
    let release = hold_lane(&rig);
    let lane = Arc::clone(&rig.lane);
    let waiter = thread::spawn(move || lane.run_awaited(queued(action("queued")), WAIT_TIMEOUT));
    // The waiter's job is pending behind the held call.
    rig.lane.wait_pending(1);

    rig.lane.close();
    release.send(()).unwrap();

    assert_eq!(waiter.join().unwrap().unwrap_err(), LaneError::Closed);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.lane.enqueue(queued(action("after close")));
    assert_eq!(
        rig.lane
            .run_awaited(queued(action("later")), WAIT_TIMEOUT)
            .unwrap_err(),
        LaneError::Closed
    );
    assert_eq!(
        rig.fake.calls_so_far(),
        vec![vec![Event::Shortcut("hold".into())]]
    );
}

#[test]
fn a_stats_call_waits_its_turn_behind_the_updates_queued_before_it() {
    let rig = rig();
    let release = hold_lane(&rig);
    rig.lane.enqueue(queued(action("update")));
    let lane = Arc::clone(&rig.lane);
    let asking = thread::spawn(move || lane.run_stats("log", WAIT_TIMEOUT));

    rig.lane.wait_pending(2);
    assert!(
        rig.fake.stats_after_updates.lock().unwrap().is_empty(),
        "stats ran while the lane was held"
    );
    release.send(()).unwrap();

    assert_eq!(asking.join().unwrap().unwrap(), "stats of log");
    assert_eq!(
        *rig.fake.stats_after_updates.lock().unwrap(),
        vec![2],
        "the held call and the update ran before the stats"
    );
}

#[test]
fn a_call_that_ends_after_the_lane_closed_is_not_settled_and_asks_for_no_wake() {
    let rig = rig();
    rig.fake.wakes_to_ask.store(1, Ordering::SeqCst);
    let release = hold_lane(&rig);

    rig.lane.close();
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.fake.settled.lock().unwrap().is_empty(),
        "a gadget that was turned off has no effects to carry out"
    );
    assert!(rig.timers.delays().is_empty(), "and no wake to arm");
}

#[test]
fn a_caller_waiting_for_a_call_that_ends_after_the_close_is_told_the_gadget_is_off() {
    let rig = rig();
    let (entered, release) = rig.fake.hold_next_call();
    let lane = Arc::clone(&rig.lane);
    let waiter = thread::spawn(move || lane.run_awaited(queued(action("run")), WAIT_TIMEOUT));
    entered
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the call is inside");

    rig.lane.close();
    release.send(()).unwrap();

    assert_eq!(waiter.join().unwrap().unwrap_err(), LaneError::Closed);
    assert!(rig.fake.settled.lock().unwrap().is_empty());
}

#[test]
fn wait_idle_returns_when_the_call_ends_and_times_out_while_it_runs() {
    let rig = rig();
    let release = hold_lane(&rig);

    assert!(!rig.lane.wait_idle(Duration::from_millis(30)));
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
}

// ─── wakes ───────────────────────────────────────────

#[test]
fn two_wake_requests_make_one_call_with_no_events() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.request_wake();
    rig.lane.request_wake();
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(2));
    assert_eq!(calls, vec![Vec::<Event>::new()]);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.calls_so_far().len(), 2);
}

#[test]
fn a_pending_event_runs_before_the_wake_call() {
    let rig = rig();
    let release = hold_lane(&rig);

    rig.lane.enqueue(queued(tick("a")));
    rig.lane.request_wake();
    release.send(()).unwrap();

    let calls = after_hold(rig.fake.wait_for_calls(3));
    assert_eq!(calls, vec![vec![tick("a")], vec![]]);
}

#[test]
fn a_call_that_asks_to_be_called_again_is_woken_no_sooner_than_the_floor() {
    let rig = rig();
    rig.fake.wakes_to_ask.store(1, Ordering::SeqCst);

    rig.lane
        .run_awaited(queued(action("a")), WAIT_TIMEOUT)
        .unwrap();

    assert_eq!(rig.timers.delays(), vec![Duration::from_millis(50)]);
    assert_eq!(rig.fake.calls_so_far().len(), 1, "no call before the timer");
    rig.timers.fire_all();
    let calls = rig.fake.wait_for_calls(2);
    assert_eq!(calls[1], Vec::<Event>::new());
}

#[test]
fn two_hundred_consecutive_self_wakes_write_one_warning() {
    let rig = rig();
    rig.fake.wakes_to_ask.store(250, Ordering::SeqCst);
    rig.lane
        .run_awaited(queued(action("a")), WAIT_TIMEOUT)
        .unwrap();

    for round in 1..=210 {
        rig.timers.fire_all();
        rig.fake.wait_for_calls(round + 1);
        assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    }

    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(warns.len(), 1, "{warns:?}");
    assert!(warns[0].contains("200"), "{warns:?}");
}

#[test]
fn a_call_that_does_not_ask_for_a_wake_ends_the_run_of_self_wakes() {
    let rig = rig();
    rig.fake.wakes_to_ask.store(1, Ordering::SeqCst);
    rig.lane
        .run_awaited(queued(action("a")), WAIT_TIMEOUT)
        .unwrap();
    rig.timers.fire_all();
    rig.fake.wait_for_calls(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert!(rig.timers.delays().is_empty(), "no further wake is due");
}

#[test]
fn events_queued_before_open_wait_and_run_in_order_at_open() {
    let rig = held_rig();
    rig.lane.enqueue(queued(tick("a")));
    rig.lane.enqueue(queued(setting("k", "1")));

    assert!(
        !rig.lane.shared.lock().draining,
        "a held lane starts no drain"
    );
    assert!(rig.fake.calls_so_far().is_empty());

    rig.lane.open();

    assert_eq!(
        rig.fake.wait_for_calls(1),
        vec![vec![tick("a"), setting("k", "1")]]
    );
}

#[test]
fn a_held_lane_that_closes_never_runs_what_it_queued() {
    let rig = held_rig();
    rig.lane.enqueue(queued(tick("a")));

    rig.lane.close();
    rig.lane.open();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.fake.calls_so_far().is_empty());
}

#[test]
fn a_lane_that_was_not_held_runs_at_once() {
    let rig = rig();
    rig.lane.enqueue(queued(tick("a")));

    assert_eq!(rig.fake.wait_for_calls(1), vec![vec![tick("a")]]);
}

// ─── view sessions ───────────────────────────────────

/// What a session's channel received. A thread moves each message from
/// the channel into a queue the test waits on with a deadline.
struct Received {
    arrived: Mutex<mpsc::Receiver<ViewMessage>>,
    seen: Mutex<Vec<String>>,
}

impl Received {
    fn wait(&self, count: usize) -> Vec<String> {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        let arrived = self.arrived.lock().unwrap();
        let mut seen = self.seen.lock().unwrap();
        while seen.len() < count {
            let left = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("{count} messages should have come: {seen:?}"));
            let message = arrived
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("{count} messages should have come: {seen:?}"));
            seen.push(describe(&message));
        }
        seen.clone()
    }

    fn so_far(&self) -> Vec<String> {
        let arrived = self.arrived.lock().unwrap();
        let mut seen = self.seen.lock().unwrap();
        while let Ok(message) = arrived.try_recv() {
            seen.push(describe(&message));
        }
        seen.clone()
    }
}

fn describe(message: &ViewMessage) -> String {
    match message {
        ViewMessage::Update {
            session,
            version,
            refused,
            failed,
            covered,
            entry,
            ..
        } => format!(
            "update {} v{version} c{covered} {entry:?}{}{}",
            session.0,
            refused
                .as_ref()
                .map(|r| format!(" refused:{r}"))
                .unwrap_or_default(),
            failed
                .as_ref()
                .map(|f| format!(" failed:{f}"))
                .unwrap_or_default(),
        ),
        ViewMessage::Failed { session, reason } => format!("failed {} {reason}", session.0),
        ViewMessage::Ended { session, reason } => format!("ended {} {reason:?}", session.0),
    }
}

fn view_sink() -> (ViewSink, Arc<Received>) {
    let (sink, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let (forward, arrived) = mpsc::channel();
    thread::spawn(move || {
        while let Some(message) = receiver.blocking_recv() {
            if forward.send(message).is_err() {
                return;
            }
        }
    });
    let received = Arc::new(Received {
        arrived: Mutex::new(arrived),
        seen: Mutex::new(Vec::new()),
    });
    (sink, received)
}

fn request(view: &str) -> OpenView {
    OpenView {
        surface: Default::default(),
        view: view.into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

fn query(text: &str) -> UiEvent {
    UiEvent::Query(text.into())
}

/// A lane with one open session, its sink and the session's id.
fn open_session(rig: &Rig) -> (SessionId, Arc<Received>) {
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    received.wait(1);
    (id, received)
}

#[test]
fn open_then_update_then_close_reach_the_target_in_order() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    assert_eq!(received.so_far(), ["update 1 v0 c0 OpenUser"]);

    let seq = ViewSessions::send(&*rig.lane, id, query("mi"), None).expect("open");
    assert_eq!(seq, 1);
    received.wait(2);
    ViewSessions::close(&*rig.lane, id);

    assert_eq!(rig.fake.wait_order(3), ["open:1", "update:1", "close:1"]);
    assert_eq!(received.so_far()[1], "update 1 v0 c1 Update");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.lane.shared.lock().sessions.count(), 0);
}

#[test]
fn an_excerpt_ask_starts_a_call_without_events_that_carries_it() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    let excerpt = CollectionExcerpt {
        key_path: "letters".into(),
        start: 5_000,
        count: 60,
        selected: Some("l5010".into()),
        visible: 5_000..5_008,
    };
    ViewSessions::want_excerpt(&*rig.lane, id, excerpt.clone());
    received.wait(2);
    let updates = rig.fake.session_updates.lock().unwrap().clone();
    let [(_, events, host)] = &updates[..] else {
        panic!("one update: {updates:?}");
    };
    assert!(events.is_empty());
    assert_eq!(host.excerpts, [excerpt]);
}

/// A reply whose valid tree shows one image per key, with `bytes`
/// for each key in `sent`.
fn picture_reply(keys: &[&str], sent: &[&str], bytes: &Arc<[u8]>) -> SessionOutcome {
    use torchsnap_ui_kit::primitives::ImageSource;
    let images: Vec<serde_json::Value> = keys
        .iter()
        .map(
            |key| serde_json::json!({ "image": { "source": { "key": key }, "alt": "decorative" } }),
        )
        .collect();
    let tree = crate::test_trees::view_tree(&serde_json::json!({ "div": { "children": images } }));
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(tree),
            images: sent
                .iter()
                .map(|key| {
                    (
                        ImageSource::Key((*key).into()),
                        torchsnap_gadget_services::host_api::views::Picture::Held(Arc::clone(
                            bytes,
                        )),
                    )
                })
                .collect(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

#[test]
fn a_paint_that_makes_room_starts_a_call_that_lists_the_missing_image() {
    let rig = rig();
    let four: Arc<[u8]> = Arc::from(vec![1u8; 4 * 1024 * 1024]);
    rig.fake
        .answer_sessions_with(picture_reply(&["old"], &["old"], &four));
    let (id, received) = open_session(&rig);
    let keys: Vec<String> = (0..8).map(|n| format!("k{n}")).collect();
    let names: Vec<&str> = keys.iter().map(String::as_str).collect();
    rig.fake
        .answer_sessions_with(picture_reply(&names, &names, &four));
    ViewSessions::send(&*rig.lane, id, query("x"), None);
    received.wait(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.session_updates.lock().unwrap().len(), 1);

    ViewSessions::report_painted(&*rig.lane, id, 2);
    received.wait(3);
    let updates = rig.fake.session_updates.lock().unwrap().clone();
    let (_, events, host) = updates.last().expect("the call the paint started");
    assert!(events.is_empty());
    assert_eq!(host.images_missing, ["k7"]);
}

/// A reply whose valid tree is one markdown node, the root at `/#0`,
/// whose first link goes to `url`.
fn link_reply(url: &str) -> SessionOutcome {
    let tree = crate::test_trees::view_tree(
        &serde_json::json!({ "markdown": { "source": format!("[go]({url})") } }),
    );
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(tree),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

fn user() -> Stamp {
    Stamp {
        value: 1,
        user_event_at: Instant::now(),
    }
}

#[test]
fn a_link_of_a_held_tree_opens_through_the_target() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(link_reply("https://example.com/a"));
    let (id, _received) = open_session(&rig);
    let opened = ViewSessions::open_link(&*rig.lane, id, 1, "/#0", 0, user()).expect("opens");
    assert_eq!(opened.host(), "example.com");
    assert_eq!(
        *rig.fake.opened_links.lock().unwrap(),
        ["https://example.com/a"]
    );
}

#[test]
fn a_link_and_an_action_never_answer_each_others_lookup() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(link_reply("https://example.com/a"));
    let (id, _received) = open_session(&rig);
    assert_eq!(
        ViewSessions::activate(
            &*rig.lane,
            id,
            1,
            "/#0",
            torchsnap_ui_kit::Slot::Primary,
            user()
        ),
        None,
        "a link is no action"
    );
    assert_eq!(
        ViewSessions::open_link(&*rig.lane, id, 1, "/#0", 1, user()),
        Err(LinkRefused::NoSuchLink),
        "the document has one link"
    );
    assert_eq!(
        ViewSessions::open_link(&*rig.lane, id, 2, "/#0", 0, user()),
        Err(LinkRefused::NoSuchLink),
        "a version the session never had"
    );
}

#[test]
fn a_link_of_a_closed_session_or_lane_does_not_open() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(link_reply("https://example.com/a"));
    let (id, _received) = open_session(&rig);
    // Escape closed the view while a click on its link still waited.
    ViewSessions::close(&*rig.lane, id);
    assert_eq!(
        ViewSessions::open_link(&*rig.lane, id, 1, "/#0", 0, user()),
        Err(LinkRefused::NotOpen)
    );

    let other = self::rig();
    other
        .fake
        .answer_sessions_with(link_reply("https://example.com/a"));
    let (id, _received) = open_session(&other);
    other.lane.close();
    assert_eq!(
        ViewSessions::open_link(&*other.lane, id, 1, "/#0", 0, user()),
        Err(LinkRefused::NotOpen)
    );
    assert!(rig.fake.opened_links.lock().unwrap().is_empty());
    assert!(other.fake.opened_links.lock().unwrap().is_empty());
}

#[test]
fn a_link_opens_at_once_while_a_view_call_runs() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(link_reply("https://example.com/a"));
    let (id, _received) = open_session(&rig);
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, id, query("x"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the call runs");
    ViewSessions::open_link(&*rig.lane, id, 1, "/#0", 0, user())
        .expect("opens while the call is held");
    release.send(()).expect("lets go");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
}

#[test]
fn an_excerpt_ask_on_a_closed_lane_does_nothing() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.lane.close();
    ViewSessions::want_excerpt(
        &*rig.lane,
        id,
        CollectionExcerpt {
            key_path: "letters".into(),
            start: 0,
            count: 50,
            selected: None,
            visible: 0..8,
        },
    );
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.fake.session_updates.lock().unwrap().is_empty());
    assert_eq!(received.wait(2).len(), 2, "the open and the end");
}

#[test]
fn a_close_while_opening_calls_nothing() {
    let rig = held_rig();
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    ViewSessions::close(&*rig.lane, id);
    rig.lane.open();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.fake.order_so_far().is_empty());
    assert!(received.so_far().is_empty());
    assert_eq!(rig.lane.shared.lock().sessions.count(), 0);
}

#[test]
fn a_close_during_a_running_open_calls_close_after_it() {
    let rig = rig();
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    ViewSessions::close(&*rig.lane, id);
    release.send(()).unwrap();

    assert_eq!(rig.fake.wait_order(2), ["open:1", "close:1"]);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        received.so_far().is_empty(),
        "a closed session hears nothing"
    );
    assert_eq!(rig.lane.shared.lock().sessions.count(), 0);
}

#[test]
fn a_close_during_an_open_that_fails_calls_nothing_after_it() {
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("cannot open".into()),
        wake_gadget: false,
        op: None,
    });
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    ViewSessions::close(&*rig.lane, id);
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.order_so_far(), ["open:1"]);
    assert!(received.so_far().is_empty());
    assert_eq!(rig.lane.shared.lock().sessions.count(), 0);
}

#[test]
fn an_open_that_fails_reports_the_reason_and_leaves_no_session() {
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("cannot open".into()),
        wake_gadget: false,
        op: None,
    });
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");

    assert_eq!(received.wait(1), ["failed 1 cannot open"]);
    assert_eq!(ViewSessions::send(&*rig.lane, id, query("x"), None), None);
    ViewSessions::close(&*rig.lane, id);
    let (sink, again) = view_sink();
    ViewSessions::open(&*rig.lane, request("list"), sink).expect("the failed one is gone");
    assert_eq!(again.wait(1), ["update 2 v0 c0 OpenUser"]);
}

#[test]
fn an_update_returning_err_keeps_the_session_and_its_tree() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("no such entry".into()),
        wake_gadget: false,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert_eq!(
        received.wait(2)[1],
        "update 1 v0 c1 Update failed:no such entry"
    );

    ViewSessions::send(&*rig.lane, id, query("b"), None);
    received.wait(3);
    let updates = rig.fake.session_updates.lock().unwrap().clone();
    assert_eq!(
        updates
            .iter()
            .map(|(_, _, host)| host.resend)
            .collect::<Vec<_>>(),
        [false, false],
        "a failed call refused no tree"
    );
}

#[test]
fn a_refused_tree_asks_the_next_call_to_send_it_again() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Refused("two status lines".into()),
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert_eq!(
        received.wait(2)[1],
        "update 1 v0 c1 Update refused:two status lines"
    );

    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("busy".into()),
        wake_gadget: false,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("b"), None);
    received.wait(3);
    ViewSessions::send(&*rig.lane, id, query("c"), None);
    received.wait(4);
    let resends: Vec<bool> = rig
        .fake
        .session_updates
        .lock()
        .unwrap()
        .iter()
        .map(|(_, _, host)| host.resend)
        .collect();
    assert_eq!(
        resends,
        [false, true, true],
        "an error answers nothing, so the next call asks again"
    );
    ViewSessions::send(&*rig.lane, id, query("d"), None);
    received.wait(5);
    let last = rig.fake.session_updates.lock().unwrap().last().cloned();
    assert_eq!(
        last.map(|(_, _, host)| host.resend),
        Some(false),
        "a good reply ends it"
    );
}

#[test]
fn a_result_of_a_session_closed_meanwhile_is_discarded_but_its_wake_runs() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: vec![torchsnap_gadget_ui::Effect::Dismiss],
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: true,
        op: None,
    });
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the update runs");
    ViewSessions::close(&*rig.lane, id);
    release.send(()).unwrap();

    let order = rig.fake.wait_order(4);
    assert_eq!(order[..2], ["open:1", "update:1"]);
    assert!(order[2..].contains(&"close:1".to_owned()), "{order:?}");
    assert!(
        order[2..].contains(&"gadget".to_owned()),
        "the wake ran: {order:?}"
    );
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(received.so_far(), ["update 1 v0 c0 OpenUser"]);
}

#[test]
fn open_then_close_in_one_frame_leaves_no_session() {
    let rig = rig();
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    ViewSessions::close(&*rig.lane, id);

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    let order = rig.fake.order_so_far();
    // The open either never reached the guest or was closed after it.
    assert!(
        order.is_empty() || order == ["open:1", "close:1"],
        "{order:?}"
    );
    assert_eq!(rig.lane.shared.lock().sessions.count(), 0);
    assert!(received.so_far().is_empty() || received.so_far().len() == 1);
}

#[test]
fn a_new_open_right_after_closing_the_old_one_is_never_refused() {
    let rig = rig();
    let (first, _received) = open_session(&rig);
    let release = hold_lane(&rig);

    ViewSessions::close(&*rig.lane, first);
    let (sink, second_received) = view_sink();
    let second =
        ViewSessions::open(&*rig.lane, request("entry"), sink).expect("the old session is closing");
    release.send(()).unwrap();

    assert_eq!(second, SessionId(2));
    second_received.wait(1);
    let mut order = rig.fake.wait_order(4)[2..].to_vec();
    order.sort();
    assert_eq!(order, ["close:1", "open:2"]);
}

#[test]
fn a_second_live_session_of_one_gadget_is_refused() {
    let rig = rig();
    let (_first, _received) = open_session(&rig);
    let (sink, _second) = view_sink();
    assert_eq!(
        ViewSessions::open(&*rig.lane, request("entry"), sink),
        Err(OpenRefused::AlreadyOpen)
    );
}

#[test]
fn sessions_and_the_gadget_scope_take_turns_on_the_lane() {
    let rig = rig();
    let (a, received_a) = open_session(&rig);
    let (sink, received_b) = view_sink();
    // The launcher shows one view at a time, but the lane takes turns
    // with any number of sessions; the second one is put in place
    // past the launcher's guard.
    rig.lane
        .shared
        .lock()
        .sessions
        .force_open_for_test(SessionId(2), sink);
    let b = SessionId(2);

    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, a, query("a1"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("a's call runs");
    // While a's call runs: more for a, one for b, one for the gadget.
    ViewSessions::send(&*rig.lane, a, query("a2"), None);
    ViewSessions::send(&*rig.lane, b, query("b1"), None);
    rig.lane.enqueue(queued(action("g")));
    release.send(()).unwrap();

    let order = rig.fake.wait_order(5);
    assert_eq!(
        order,
        ["open:1", "update:1", "gadget:g", "update:2", "update:1"]
    );
    received_a.wait(3);
    received_b.wait(1);
}

#[test]
fn session_ids_grow_per_gadget_and_are_never_reused() {
    let ids = Arc::new(AtomicU64::new(0));
    let lane_of = || {
        GadgetLane::build(
            Arc::new(Fake::default()),
            FakeClock::new(),
            Arc::new(ManualTimers::default()),
            LaneConfig::default(),
            true,
            Arc::clone(&ids),
        )
    };
    let first = lane_of();
    let (sink, _r) = view_sink();
    let one = ViewSessions::open(&first, request("list"), sink.clone()).expect("opens");
    ViewSessions::close(&first, one);
    assert!(first.wait_idle(WAIT_TIMEOUT));
    first.close_with(EndReason::Disabled);

    // The next instance's lane counts on.
    let second = lane_of();
    let two = ViewSessions::open(&second, request("list"), sink).expect("opens");
    assert_eq!((one, two), (SessionId(1), SessionId(2)));
}

#[test]
fn closing_the_lane_ends_every_session_and_names_the_ones_owed_a_close() {
    let rig = rig();
    let (open, received) = open_session(&rig);
    let release = hold_lane(&rig);
    let (sink, waiting) = view_sink();
    rig.lane
        .shared
        .lock()
        .sessions
        .force_open_for_test(SessionId(7), sink);

    rig.lane.close_with(EndReason::Crashed);
    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert_eq!(rig.lane.take_owed_closes(), [open, SessionId(7)]);
    assert_eq!(received.wait(2)[1], "ended 1 Crashed");
    assert_eq!(waiting.wait(1), ["ended 7 Crashed"]);
    assert_eq!(ViewSessions::send(&*rig.lane, open, query("x"), None), None);
    let (sink, _r) = view_sink();
    assert_eq!(
        ViewSessions::open(&*rig.lane, request("list"), sink),
        Err(OpenRefused::Closed)
    );
}

#[test]
fn no_update_follows_the_end_of_a_session() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the update runs");
    rig.lane.close_with(EndReason::Disabled);
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        received.wait(2),
        ["update 1 v0 c0 OpenUser", "ended 1 Disabled"]
    );
    assert_eq!(received.so_far().len(), 2, "no update after the end");
}

#[test]
fn a_panic_in_a_session_call_ends_that_session() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.panic_on_session.store(true, Ordering::SeqCst);
    ViewSessions::send(&*rig.lane, id, query("a"), None);

    assert_eq!(received.wait(2)[1], "ended 1 Failed");
    assert_eq!(
        rig.fake.wait_order(2),
        ["open:1", "close:1"],
        "the view hears its close"
    );
    assert_eq!(ViewSessions::send(&*rig.lane, id, query("b"), None), None);
    ViewSessions::close(&*rig.lane, id);
    rig.lane.enqueue(queued(tick("still")));
    assert_eq!(rig.fake.wait_for_calls(1), vec![vec![tick("still")]]);
}

// ----- the target hears when a session is closed and forgotten -----

fn marks(rig: &Rig) -> Vec<String> {
    rig.fake.marks.lock().unwrap().clone()
}

#[test]
fn the_target_hears_a_launcher_close_at_once_and_the_forgetting_after_the_close_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    let release = hold_lane(&rig);

    ViewSessions::close(&*rig.lane, id);

    assert_eq!(marks(&rig), ["closed:1"], "before the guest's close runs");
    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(marks(&rig), ["closed:1", "forgotten:1"]);
    assert_eq!(
        rig.fake.order_so_far().last().map(String::as_str),
        Some("close:1")
    );
}

#[test]
fn a_close_while_the_open_runs_is_told_at_once_and_forgotten_after_the_close_call() {
    let rig = rig();
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, _received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");

    ViewSessions::close(&*rig.lane, id);

    assert_eq!(
        marks(&rig),
        ["closed:1"],
        "the open is still inside the guest"
    );
    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(marks(&rig), ["closed:1", "forgotten:1"]);
    assert_eq!(rig.fake.order_so_far(), ["open:1", "close:1"]);
}

#[test]
fn a_session_closed_before_its_open_ran_is_never_told_to_the_target() {
    let rig = held_rig();
    let (sink, _received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");

    ViewSessions::close(&*rig.lane, id);
    rig.lane.open();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(marks(&rig).is_empty(), "{:?}", marks(&rig));
    assert!(rig.fake.order_so_far().is_empty(), "no call ever ran");
}

#[test]
fn a_host_panic_in_a_session_call_is_told_as_a_close_and_forgotten_after_its_close_call() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.panic_on_session.store(true, Ordering::SeqCst);

    ViewSessions::send(&*rig.lane, id, query("a"), None);

    assert_eq!(received.wait(2)[1], "ended 1 Failed");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(marks(&rig), ["closed:1", "forgotten:1"]);
}

#[test]
fn an_open_that_fails_is_told_closed_and_forgotten() {
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("cannot open".into()),
        wake_gadget: false,
        op: None,
    });
    let (sink, received) = view_sink();
    ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");

    assert_eq!(received.wait(1)[0], "failed 1 cannot open");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(marks(&rig), ["closed:1", "forgotten:1"]);
}

#[test]
fn an_open_that_fails_after_the_launcher_closed_is_told_closed_once() {
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("cannot open".into()),
        wake_gadget: false,
        op: None,
    });
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, _received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    ViewSessions::close(&*rig.lane, id);

    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(marks(&rig), ["closed:1", "forgotten:1"]);
    assert_eq!(rig.fake.order_so_far(), ["open:1"], "the view never opened");
}

#[test]
fn closing_the_lane_tells_the_target_nothing_about_its_sessions() {
    let rig = rig();
    let (_id, _received) = open_session(&rig);

    rig.lane.close();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        marks(&rig).is_empty(),
        "the target cancels everything itself"
    );
}

// ----- completions of a session's requests -----

fn batches(rig: &Rig) -> Vec<Vec<QueuedEvent>> {
    rig.fake.session_batches.lock().unwrap().clone()
}

fn dropped(rig: &Rig) -> Vec<RequestId> {
    rig.fake.dropped_completions.lock().unwrap().clone()
}

fn completed(request: RequestId) -> QueuedEvent {
    QueuedEvent::Completed(request)
}

#[test]
fn a_completion_that_lands_while_the_open_runs_reaches_the_session_after_the_open() {
    let rig = rig();
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, _received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");

    rig.lane.session_completed(id, 7, None);

    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(batches(&rig), [[completed(7)]]);
    assert!(dropped(&rig).is_empty());
}

#[test]
fn a_completion_that_lands_while_an_update_runs_waits_for_the_next_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the update runs");

    rig.lane.session_completed(id, 7, None);
    ViewSessions::send(&*rig.lane, id, query("b"), None);

    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        batches(&rig),
        [
            vec![QueuedEvent::Ui(query("a"))],
            vec![completed(7), QueuedEvent::Ui(query("b"))]
        ]
    );
}

#[test]
fn a_completion_is_a_stamped_event_of_its_own_and_moves_no_seq() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.lane
        .session_completed(id, 7, Some(stamp(&rig.clock, 3)));

    received.wait(2);

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(received.so_far()[1], "update 1 v0 c0 Update", "covered 0");
    assert_eq!(
        ViewSessions::send(&*rig.lane, id, query("a"), None),
        Some(1),
        "the completion took no seq"
    );
}

#[test]
fn a_completion_for_a_closed_unknown_or_ended_session_is_left_to_the_target() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    let release = hold_lane(&rig);
    ViewSessions::close(&*rig.lane, id);

    rig.lane.session_completed(id, 7, None);
    rig.lane.session_completed(SessionId(99), 8, None);
    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.lane.close();
    rig.lane.session_completed(id, 9, None);

    assert_eq!(dropped(&rig), [7, 8, 9]);
    assert!(batches(&rig).is_empty());
}

#[test]
fn a_batch_of_only_stale_completions_runs_no_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.gone.lock().unwrap().insert(7);

    rig.lane.session_completed(id, 7, None);

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(batches(&rig).is_empty(), "no guest call for nothing");
    assert_eq!(rig.fake.order_so_far(), ["open:1"]);
    assert!(dropped(&rig).is_empty(), "the table already forgot it");
}

#[test]
fn a_wake_that_waits_beside_only_stale_completions_still_gets_its_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.gone.lock().unwrap().insert(7);
    let release = hold_lane(&rig);
    rig.lane.session_completed(id, 7, None);
    assert!(rig.lane.shared.lock().sessions.mark_woken(id));

    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        batches(&rig),
        [Vec::<QueuedEvent>::new()],
        "one call without events: the wake is not lost with the stale completion"
    );
}

#[test]
fn a_stale_completion_beside_a_live_event_is_dropped_before_the_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.gone.lock().unwrap().insert(7);
    let release = hold_lane(&rig);

    rig.lane.session_completed(id, 7, None);
    rig.lane.session_completed(id, 8, None);
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        batches(&rig),
        [vec![completed(8), QueuedEvent::Ui(query("a"))]]
    );
}

#[test]
fn a_notify_during_a_turn_of_only_stale_completions_still_reaches_the_view() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.clock.advance(Duration::from_secs(1));
    rig.fake.gone.lock().unwrap().insert(7);
    // The notify arrives while the turn's calls are being looked at.
    let lane = Arc::downgrade(&rig.lane);
    *rig.fake.on_deliver.lock().unwrap() = Some(Box::new(move || {
        if let Some(lane) = lane.upgrade() {
            lane.notify(Some(id), "changed");
        }
    }));

    rig.lane.session_completed(id, 7, None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    *rig.fake.on_deliver.lock().unwrap() = None;

    // No view call ran, so the hold since the last one is long over.
    assert_eq!(
        rig.timers.delays(),
        [Duration::ZERO],
        "the release is armed"
    );
    rig.timers.fire_all();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        batches(&rig),
        [vec![QueuedEvent::Ui(UiEvent::Message("changed".into()))]]
    );
}

// ----- wakes between owners -----

/// An answer that says the call woke tasks of `sessions`.
fn waking(sessions: &[u64]) -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            wake: sessions.iter().map(|id| SessionId(*id)).collect(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

/// Opens session `id` without the launcher's guard, beside the first.
fn also_open(rig: &Rig, id: u64) -> Arc<Received> {
    let (sink, received) = view_sink();
    rig.lane
        .shared
        .lock()
        .sessions
        .force_open_for_test(SessionId(id), sink);
    received
}

fn calls_of(rig: &Rig, call: &str) -> usize {
    rig.fake
        .order_so_far()
        .iter()
        .filter(|done| done.as_str() == call)
        .count()
}

#[test]
fn a_gadget_call_that_woke_a_session_gets_the_session_a_call_with_no_events() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.sessions_to_wake.lock().unwrap().push(id);

    rig.lane.enqueue(queued(action("go")));

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(batches(&rig), [Vec::<QueuedEvent>::new()]);
    assert_eq!(rig.fake.order_so_far(), ["open:1", "gadget:go", "update:1"]);
}

#[test]
fn wake_honours_only_the_first_eight_entries() {
    let rig = rig();
    let (_first, _received) = open_session(&rig);
    let _nine = also_open(&rig, 9);
    let mut padded: Vec<SessionId> = (100..108).map(SessionId).collect();
    padded.push(SessionId(9));
    *rig.fake.sessions_to_wake.lock().unwrap() = padded;

    rig.lane.enqueue(queued(action("padded")));
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:9"), 0, "the ninth entry is not read");

    rig.fake.sessions_to_wake.lock().unwrap().push(SessionId(9));
    rig.lane.enqueue(queued(action("honest")));
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:9"), 1);
}

#[test]
fn an_unknown_foreign_or_closed_session_in_wake_is_ignored() {
    let rig = rig();
    let (closed, _received) = open_session(&rig);
    let release = hold_lane(&rig);
    ViewSessions::close(&*rig.lane, closed);
    *rig.fake.sessions_to_wake.lock().unwrap() = vec![closed, SessionId(99)];

    rig.lane.enqueue(queued(action("go")));
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:1"), 0);
    assert_eq!(calls_of(&rig, "update:99"), 0);
}

#[test]
fn a_discarded_result_still_applies_its_wake_but_not_its_subscriptions() {
    let rig = rig();
    let (first, _received) = open_session(&rig);
    let _second = also_open(&rig, 2);
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            wake: vec![SessionId(2)],
            subscriptions: vec![
                torchsnap_gadget_services::host_api::views::ViewSubscription::Every {
                    key: "t".into(),
                    milliseconds: 1_000,
                    placement: torchsnap_gadget_ui::TimerPlacement::Exactly,
                },
            ],
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, first, query("a"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the update runs");
    ViewSessions::close(&*rig.lane, first);

    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:2"), 1, "the other session was woken");
    assert!(
        rig.timers.delays().is_empty(),
        "no timer of a closed session"
    );
}

#[test]
fn a_session_naming_itself_is_called_again_after_the_floor() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.answer_sessions_with(waking(&[id.0]));

    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert_eq!(calls_of(&rig, "update:1"), 1, "not again at once");
    assert_eq!(rig.timers.delays(), [Duration::from_millis(50)]);
    rig.timers.fire_all();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:1"), 2);
    assert_eq!(batches(&rig).last(), Some(&Vec::new()), "no events");
}

#[test]
fn two_sessions_waking_each_other_run_eight_calls_at_once_and_wait_for_the_floor_after() {
    let rig = rig();
    let (first, _received) = open_session(&rig);
    let _second = also_open(&rig, 2);
    for call in 0..9 {
        rig.fake
            .answer_sessions_with(waking(&[if call % 2 == 0 { 2 } else { 1 }]));
    }

    ViewSessions::send(&*rig.lane, first, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    let updates = calls_of(&rig, "update:1") + calls_of(&rig, "update:2");
    assert_eq!(updates, 9, "the query's call and eight wakes");
    assert_eq!(rig.timers.delays(), [Duration::from_millis(50)]);
    rig.timers.fire_all();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:1") + calls_of(&rig, "update:2"), 10);
}

#[test]
fn a_call_that_carries_an_event_starts_the_count_of_cross_wakes_again() {
    let rig = rig();
    let (first, _received) = open_session(&rig);
    let _second = also_open(&rig, 2);
    for call in 0..3 {
        rig.fake
            .answer_sessions_with(waking(&[if call % 2 == 0 { 2 } else { 1 }]));
    }
    ViewSessions::send(&*rig.lane, first, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.lane.shared.lock().cross_wakes, 3);

    ViewSessions::send(&*rig.lane, first, query("b"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert_eq!(rig.lane.shared.lock().cross_wakes, 0);
}

#[test]
fn two_hundred_cross_wakes_write_one_warning() {
    let rig = rig();
    let (first, _received) = open_session(&rig);
    let _second = also_open(&rig, 2);
    for call in 0..230 {
        rig.fake
            .answer_sessions_with(waking(&[if call % 2 == 0 { 2 } else { 1 }]));
    }
    ViewSessions::send(&*rig.lane, first, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    for _ in 0..205 {
        rig.timers.fire_all();
        assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    }

    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(warns.len(), 1, "{warns:?}");
    assert!(warns[0].contains("keep waking each other"), "{warns:?}");
    assert!(warns[0].contains("200"), "{warns:?}");
}

#[test]
fn a_view_that_never_settles_writes_one_warning_at_two_hundred_wakes_of_itself() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    for _ in 0..230 {
        rig.fake.answer_sessions_with(waking(&[id.0]));
    }
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    for _ in 0..205 {
        rig.timers.fire_all();
        assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    }

    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(warns.len(), 1, "{warns:?}");
    assert!(
        warns[0].contains("asked to be called again 200 times in a row"),
        "{warns:?}"
    );
}

#[test]
fn a_close_the_target_wants_a_gadget_call_after_makes_exactly_one() {
    let rig = rig();
    rig.fake.after_close.store(true, Ordering::SeqCst);
    let (id, _received) = open_session(&rig);

    ViewSessions::close(&*rig.lane, id);

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.calls_so_far(), [Vec::<Event>::new()]);
}

#[test]
fn a_close_the_target_wants_no_gadget_call_after_makes_none() {
    let rig = rig();
    let (id, _received) = open_session(&rig);

    ViewSessions::close(&*rig.lane, id);

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.fake.calls_so_far().is_empty());
}

#[test]
fn an_update_without_launcher_events_reports_the_last_covered_as_zero() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    received.wait(2);
    rig.fake.sessions_to_wake.lock().unwrap().push(id);

    rig.lane.enqueue(queued(action("go")));

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(received.wait(3)[2], "update 1 v0 c0 Update");
}

// ----- tasks of a native view -----

#[test]
fn a_native_task_done_reaches_the_session_in_its_next_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);

    rig.lane.native_task(id, TaskSignal::Done(5));

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(batches(&rig), [vec![QueuedEvent::TaskDone(5)]]);
}

#[test]
fn a_native_task_panic_ends_the_session_failed_and_its_view_hears_its_close() {
    let rig = rig();
    let (id, received) = open_session(&rig);

    rig.lane.native_task(id, TaskSignal::Panicked);

    assert_eq!(received.wait(2)[1], "ended 1 Failed");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.order_so_far(), ["open:1", "close:1"]);
    assert_eq!(marks(&rig), ["closed:1", "forgotten:1"]);
}

#[test]
fn a_native_task_warning_goes_to_the_target() {
    let rig = rig();
    let (id, _received) = open_session(&rig);

    rig.lane
        .native_task(id, TaskSignal::Warning("the task `sync` failed".into()));

    assert_eq!(*rig.fake.warns.lock().unwrap(), ["the task `sync` failed"]);
    assert_eq!(
        *rig.fake.session_warns.lock().unwrap(),
        [(id, "the task `sync` failed".to_owned())]
    );
}

#[test]
fn a_valid_tree_raises_the_version() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    let view = crate::test_trees::view_tree(&crate::test_trees::text("x"));
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(view),
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert_eq!(received.wait(2)[1], "update 1 v1 c1 Update");
}

#[test]
fn an_open_running_when_the_lane_closes_is_owed_a_close_once_it_returns() {
    let rig = rig();
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    rig.lane.close_with(EndReason::Disabled);
    assert!(
        rig.lane.take_owed_closes().is_empty(),
        "the open has not returned"
    );
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.lane.take_owed_closes(), [id]);
    assert_eq!(received.wait(1), ["ended 1 Disabled"]);
    assert!(rig.lane.take_owed_closes().is_empty(), "taken once");
}

#[test]
fn a_dropped_activation_is_written_down_without_the_lanes_lock() {
    let rig = rig();
    let lane = Arc::downgrade(&rig.lane);
    *rig.fake.on_debug.lock().unwrap() = Some(Box::new(move || {
        if let Some(lane) = lane.upgrade() {
            lane.take_owed_closes();
        }
    }));

    let (done, finished) = mpsc::channel();
    let activating = Arc::clone(&rig.lane);
    let at = stamp(&rig.clock, 1);
    std::thread::spawn(move || {
        let activated = ViewSessions::activate(
            &*activating,
            SessionId(99),
            1,
            "/c/h1",
            torchsnap_ui_kit::Slot::Primary,
            at,
        );
        done.send(activated.is_none()).unwrap();
    });

    assert_eq!(
        finished.recv_timeout(WAIT_TIMEOUT),
        Ok(true),
        "the record of the drop takes the lane's lock again"
    );
}

#[test]
fn a_second_close_of_the_lane_keeps_the_close_an_open_still_running_is_owed() {
    let rig = rig();
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, received) = view_sink();
    let marker = sink.clone();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    // The quit ends the sessions, then the gadget's stop ends them again.
    rig.lane.close_with(EndReason::Disabled);
    rig.lane.close_with(EndReason::Disabled);
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.lane.take_owed_closes(), [id]);
    // The lane has sent all it will send. The marker follows it through
    // the same channel, so when the marker has arrived, every end of
    // the session has arrived before it.
    marker
        .send(ViewMessage::Ended {
            session: SessionId(99),
            reason: EndReason::Failed,
        })
        .expect("the receiver lives");
    assert_eq!(
        received.wait(2),
        ["ended 1 Disabled", "ended 99 Failed"],
        "one end"
    );
}

#[test]
fn an_open_that_fails_after_the_lane_closed_is_owed_nothing() {
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("cannot open".into()),
        wake_gadget: false,
        op: None,
    });
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, _received) = view_sink();
    ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    rig.lane.close_with(EndReason::Disabled);
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.lane.take_owed_closes().is_empty());
}

#[test]
fn a_close_running_when_the_lane_closes_is_not_owed_again() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::close(&*rig.lane, id);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the close runs");
    rig.lane.close_with(EndReason::Disabled);
    release.send(()).unwrap();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.lane.take_owed_closes().is_empty());
    assert_eq!(rig.fake.order_so_far(), ["open:1", "close:1"]);
}

#[test]
fn a_second_close_of_the_lane_sends_no_second_end() {
    let rig = rig();
    let (_id, received) = open_session(&rig);
    rig.lane.close_with(EndReason::Disabled);
    rig.lane.close_with(EndReason::Disabled);

    assert_eq!(
        received.wait(2),
        ["update 1 v0 c0 OpenUser", "ended 1 Disabled"]
    );
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(received.so_far().len(), 2, "no second end");
}

#[test]
fn a_rebuild_keeps_its_message_and_hands_gadget_wide_effects_to_the_target() {
    use torchsnap_gadget_ui::Effect;
    let rig = rig();
    let call = torchsnap_base::console::Collector::new(true)
        .log()
        .op("gadget.ui.open");
    let op = call.id();
    assert!(op.is_some(), "an enabled console numbers its operations");
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: vec![
                Effect::Dismiss,
                Effect::RerunQuery,
                Effect::ShowMessage("hi".into()),
            ],
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op,
    });
    let (sink, received) = view_sink();
    let mut open = request("list");
    open.rebuild = true;
    ViewSessions::open(&*rig.lane, open, sink).expect("opens");

    received.wait(1);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    let message = received.so_far();
    assert_eq!(message, ["update 1 v0 c0 Rebuild"]);
    assert_eq!(
        *rig.fake.honoured_view.lock().unwrap(),
        [Effect::RerunQuery]
    );
    assert_eq!(
        *rig.fake.honoured_view_ops.lock().unwrap(),
        [op],
        "the gadget-wide effects name the operation of the view call"
    );
    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(
        warns,
        ["Dropped the dismiss effect of a view's rebuild: it has no meaning there"]
    );
    assert_eq!(
        rig.fake.session_warns.lock().unwrap().len(),
        1,
        "the drop is about the session that asked for the rebuild"
    );
}

/// A view that sends a second footer line inside the note window has
/// it held back, and the console says so.
#[test]
fn a_held_back_footer_line_of_a_view_is_recorded() {
    use torchsnap_gadget_ui::Effect;
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: vec![
                Effect::ShowMessage("saved".into()),
                Effect::ShowMessage("and again".into()),
            ],
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    let (sink, _messages) = tokio::sync::mpsc::unbounded_channel();
    let mut open = request("list");
    open.rebuild = true;

    let id = ViewSessions::open(&*rig.lane, open, sink).expect("opens");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    let warns = rig.fake.warns.lock().unwrap().clone();
    assert!(
        warns.contains(&"Held back a view's footer line (one per 2 s): and again".to_owned()),
        "{warns:?}"
    );
    assert!(
        rig.fake.session_warns.lock().unwrap().contains(&(
            id,
            "Held back a view's footer line (one per 2 s): and again".to_owned()
        )),
        "the line is about the session that held it"
    );
}

#[test]
fn the_footer_lines_held_since_the_last_record_are_named_when_the_view_closes() {
    use torchsnap_gadget_ui::Effect;
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: vec![
                Effect::ShowMessage("one".into()),
                Effect::ShowMessage("two".into()),
                Effect::ShowMessage("three".into()),
            ],
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    let (sink, _messages) = tokio::sync::mpsc::unbounded_channel();
    let mut open = request("list");
    open.rebuild = true;
    let id = ViewSessions::open(&*rig.lane, open, sink).expect("opens");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    ViewSessions::close(&*rig.lane, id);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    let warns = rig.fake.warns.lock().unwrap().clone();
    assert!(
        warns.contains(&"1 more footer line of a view was held back before it ended".to_owned()),
        "{warns:?}"
    );
    assert!(
        rig.fake.session_warns.lock().unwrap().contains(&(
            id,
            "1 more footer line of a view was held back before it ended".to_owned()
        )),
        "the line is about the session that ended"
    );
}

#[test]
fn the_footer_lines_held_since_the_last_record_are_named_when_the_gadget_goes() {
    use torchsnap_gadget_ui::Effect;
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: vec![
                Effect::ShowMessage("one".into()),
                Effect::ShowMessage("two".into()),
                Effect::ShowMessage("three".into()),
            ],
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    let (sink, _messages) = tokio::sync::mpsc::unbounded_channel();
    let mut open = request("list");
    open.rebuild = true;
    let id = ViewSessions::open(&*rig.lane, open, sink).expect("opens");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    rig.lane.close();

    let warns = rig.fake.warns.lock().unwrap().clone();
    assert!(
        warns.contains(&"1 more footer line of a view was held back before it ended".to_owned()),
        "{warns:?}"
    );
    assert!(
        rig.fake.session_warns.lock().unwrap().contains(&(
            id,
            "1 more footer line of a view was held back before it ended".to_owned()
        )),
        "the line is about the session that was open when the gadget went"
    );
}

#[test]
fn an_open_without_the_users_stamp_may_ask_only_what_a_rebuild_may() {
    use torchsnap_gadget_ui::Effect;
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: vec![Effect::Dismiss, Effect::ShowMessage("hi".into())],
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    // Neither a rebuild nor stamped: no user asked for this open.
    ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    let Ok(ViewMessage::Update { effects, .. }) = messages.try_recv() else {
        panic!("an update");
    };
    assert_eq!(effects, [Effect::ShowMessage("hi".into())]);
    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(
        warns,
        [
            "Dropped the dismiss effect of a view's open without a user event: it has no meaning there"
        ]
    );
}

#[test]
fn wake_gadget_runs_one_gadget_scope_update_without_events() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: true,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("a"), None);

    assert_eq!(rig.fake.wait_order(3), ["open:1", "update:1", "gadget"]);
    assert_eq!(rig.fake.wait_for_calls(1), vec![Vec::<Event>::new()]);
    received.wait(2);
}

// ----- subscriptions and notify ---------------------------------------

use torchsnap_gadget_services::host_api::views::ViewSubscription;

fn subscribing(subscriptions: Vec<ViewSubscription>) -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: Vec::new(),
            subscriptions,
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

fn every(key: &str, milliseconds: u32) -> ViewSubscription {
    ViewSubscription::Every {
        key: key.into(),
        milliseconds,
        placement: torchsnap_gadget_ui::TimerPlacement::Exactly,
    }
}

fn updates_of(rig: &Rig) -> Vec<Vec<UiEvent>> {
    rig.fake
        .session_updates
        .lock()
        .unwrap()
        .iter()
        .map(|(_, events, _)| events.clone())
        .collect()
}

#[test]
fn every_is_clamped_to_50_ms_and_keeps_its_phase() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(subscribing(vec![every("t", 10)]));
    let (id, received) = open_session(&rig);
    assert_eq!(rig.timers.delays(), [Duration::from_millis(50)]);

    rig.fake
        .answer_sessions_with(subscribing(vec![every("t", 10)]));
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    received.wait(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.timers.delays().len(), 1, "the same key keeps its timer");

    rig.fake
        .answer_sessions_with(subscribing(vec![every("t", 10)]));
    rig.timers.fire_all();
    received.wait(3);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        updates_of(&rig),
        [vec![query("a")], vec![UiEvent::Tick("t".into())]]
    );
}

#[test]
fn a_seventeenth_session_timer_is_dropped_with_a_warning() {
    let rig = rig();
    rig.fake.answer_sessions_with(subscribing(
        (0..17)
            .map(|index| every(&format!("t{index:02}"), 500))
            .collect(),
    ));
    let (id, _received) = open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert_eq!(rig.timers.delays().len(), 16);
    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(warns.len(), 1, "{warns:?}");
    assert!(
        warns[0].contains("a view keeps at most 16 timers"),
        "{warns:?}"
    );
    let about: Vec<_> = rig
        .fake
        .session_warns
        .lock()
        .unwrap()
        .iter()
        .map(|(session, _)| *session)
        .collect();
    assert_eq!(about, [id], "the warning is about the view's session");
}

#[test]
fn a_closed_session_hears_no_tick() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(subscribing(vec![every("t", 500)]));
    let (id, _received) = open_session(&rig);
    ViewSessions::close(&*rig.lane, id);
    assert_eq!(rig.fake.wait_order(2), ["open:1", "close:1"]);

    rig.timers.fire_all();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.order_so_far(), ["open:1", "close:1"]);
    assert!(
        rig.timers.delays().is_empty(),
        "the timer did not arm again"
    );
}

#[test]
fn a_result_of_a_session_closed_meanwhile_arms_no_timer() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(subscribing(vec![every("t", 500)]));
    let (entered, release) = rig.fake.hold_next_call();
    let (sink, _received) = view_sink();
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    entered.recv_timeout(WAIT_TIMEOUT).expect("the open runs");
    ViewSessions::close(&*rig.lane, id);
    release.send(()).unwrap();

    assert_eq!(rig.fake.wait_order(2), ["open:1", "close:1"]);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.timers.delays().is_empty());
}

#[test]
fn a_refused_tree_still_updates_the_subscriptions() {
    let rig = rig();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Refused("too deep".into()),
            effects: Vec::new(),
            subscriptions: vec![every("t", 500)],
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.timers.delays(), [Duration::from_millis(500)]);
}

#[test]
fn an_update_tells_the_launcher_whether_the_view_subscribes_to_the_selection() {
    let rig = rig();
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    rig.fake
        .answer_sessions_with(subscribing(vec![ViewSubscription::Selection]));
    let id = ViewSessions::open(&*rig.lane, request("list"), sink).expect("opens");
    rig.fake.wait_order(1);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    let subscribes = |message: ViewMessage| match message {
        ViewMessage::Update {
            subscribes_selection,
            ..
        } => subscribes_selection,
        other => panic!("an update, got {other:?}"),
    };
    assert!(subscribes(messages.try_recv().expect("the open's update")));

    // An update that fails keeps the list; one that answers without the
    // selection ends it.
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Err("broke".into()),
        wake_gadget: false,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    rig.fake.wait_order(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(subscribes(messages.try_recv().expect("the failed update")));

    ViewSessions::send(&*rig.lane, id, query("b"), None);
    rig.fake.wait_order(3);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(!subscribes(messages.try_recv().expect("the next update")));
}

#[test]
fn a_setting_reaches_a_subscribed_view_after_the_gadget_scope() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(subscribing(vec![ViewSubscription::Setting("theme".into())]));
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    rig.lane.enqueue(queued(setting("theme", "dark")));
    assert_eq!(rig.fake.wait_order(3), ["open:1", "gadget", "update:1"]);
    assert_eq!(
        updates_of(&rig),
        [vec![UiEvent::Setting {
            key: "theme".into(),
            value: "dark".into()
        }]]
    );

    rig.lane.enqueue(queued(setting("other", "x")));
    rig.fake.wait_order(4);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        rig.fake.order_so_far(),
        ["open:1", "gadget", "update:1", "gadget"],
        "a key the view did not subscribe to stays with the gadget"
    );
}

#[test]
fn notify_waits_50_ms_after_a_ui_call_of_the_same_gadget() {
    let rig = rig();
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    rig.lane.notify(None, "changed");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.timers.delays(), [NOTIFY_DELAY]);
    assert!(updates_of(&rig).is_empty(), "held during the hold");

    // A release before the hold passed waits for the rest of it.
    rig.clock.advance(Duration::from_millis(20));
    rig.timers.fire_all();
    assert_eq!(rig.timers.delays(), [Duration::from_millis(30)]);
    assert!(updates_of(&rig).is_empty());

    rig.clock.advance(Duration::from_millis(30));
    rig.timers.fire_all();
    rig.fake.wait_order(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(updates_of(&rig), [vec![UiEvent::Message("changed".into())]]);
}

#[test]
fn notify_during_a_ui_call_waits_for_its_end_and_the_hold() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.clock.advance(Duration::from_secs(1));
    let (entered, release) = rig.fake.hold_next_call();
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    entered.recv_timeout(WAIT_TIMEOUT).expect("the update runs");

    rig.lane.notify(Some(id), "changed");
    assert!(rig.timers.delays().is_empty(), "armed when the call ends");
    release.send(()).unwrap();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.timers.delays(), [NOTIFY_DELAY]);

    rig.clock.advance(NOTIFY_DELAY);
    rig.timers.fire_all();
    rig.fake.wait_order(3);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        updates_of(&rig),
        [vec![query("a")], vec![UiEvent::Message("changed".into())]]
    );
}

#[test]
fn notify_long_after_a_ui_call_is_queued_at_once() {
    let rig = rig();
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.clock.advance(Duration::from_secs(1));

    rig.lane.notify(None, "changed");
    rig.fake.wait_order(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.timers.delays().is_empty());
    assert_eq!(updates_of(&rig), [vec![UiEvent::Message("changed".into())]]);
}

#[test]
fn the_65th_undelivered_message_is_dropped() {
    let rig = rig();
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    for index in 0..65 {
        rig.lane.notify(None, &format!("m{index}"));
    }
    let warns = rig.fake.warns.lock().unwrap().clone();
    assert_eq!(
        warns,
        ["Dropped a notify for 1 sessions: each holds 64 undelivered messages"]
    );
    assert!(
        rig.fake.session_warns.lock().unwrap().is_empty(),
        "a notify reaches every session, so its warning is about none"
    );

    rig.clock.advance(NOTIFY_DELAY);
    rig.timers.fire_all();
    rig.fake.wait_order(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    let updates = updates_of(&rig);
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].len(), 64);
    assert_eq!(updates[0][63], UiEvent::Message("m63".into()));
}

#[test]
fn notify_to_a_foreign_session_does_nothing() {
    let rig = rig();
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.clock.advance(Duration::from_secs(1));

    rig.lane.notify(Some(SessionId(99)), "changed");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.timers.delays().is_empty());
    assert!(updates_of(&rig).is_empty());
    let debugs = rig.fake.debugs.lock().unwrap().clone();
    assert!(
        debugs
            .iter()
            .any(|line| line == "a notify found no open session of the gadget"),
        "{debugs:?}"
    );
}

// ----- a lane after its close, and the paths that end quietly -----

/// A target that overrides only what the trait requires, to reach the
/// defaults of the others.
struct Bare;

impl LaneTarget for Bare {
    type Update = ();
    type Stats = ();

    fn update(&self, _events: &[Queued]) -> Called<()> {
        Called::from(Ok(()))
    }

    fn stats(&self, _item: &str) -> Result<(), String> {
        Ok(())
    }

    fn wants_wake(_update: &()) -> bool {
        false
    }

    fn settle(&self, _events: &[Queued], _op: Option<OpId>, _result: &Result<(), String>) {}

    fn settle_late(
        &self,
        _events: &[Queued],
        _op: Option<OpId>,
        _result: Result<(), String>,
        _took: Duration,
    ) {
    }

    fn deliver(&self, _id: RequestId) -> bool {
        true
    }

    fn open_session(&self, _id: SessionId, _request: &OpenView) -> SessionOutcome {
        same()
    }

    fn update_session(
        &self,
        _id: SessionId,
        _events: &[UiQueued],
        _host: &HostView,
    ) -> SessionOutcome {
        same()
    }

    fn close_session(&self, _id: SessionId) {}

    fn open_link(&self, _link: &ValidLink) -> Result<(), LinkRefused> {
        Ok(())
    }

    fn honour_view_effects(&self, _op: Option<OpId>, _effects: Vec<torchsnap_gadget_ui::Effect>) {}

    fn warn(&self, _message: &str) {}

    fn debug(&self, _message: &str) {}
}

#[test]
fn a_target_that_names_no_woken_sessions_wakes_none_and_hears_no_dropped_completion() {
    assert_eq!(Bare::woken(&()), Vec::<SessionId>::new());
    // The default of `drop_completion` has no effect to observe; it
    // must at least be callable.
    Bare.drop_completion(7);
    // The default of the session hooks must not need an override.
    Bare.session_closed(SessionId(1));
    Bare.session_forgotten(SessionId(1));
    assert!(!Bare.after_close());
}

#[test]
fn a_stats_call_of_a_closed_lane_answers_closed() {
    let rig = rig();
    rig.lane.close();

    assert_eq!(
        rig.lane.run_stats("item", WAIT_TIMEOUT).unwrap_err(),
        LaneError::Closed
    );
    assert!(rig.fake.stats_after_updates.lock().unwrap().is_empty());
}

#[test]
fn close_answers_a_waiting_stats_caller_with_closed() {
    let rig = rig();
    let release = hold_lane(&rig);
    let lane = Arc::clone(&rig.lane);
    let waiter = thread::spawn(move || lane.run_stats("item", WAIT_TIMEOUT));
    rig.lane.wait_pending(1);

    rig.lane.close();
    release.send(()).unwrap();

    assert_eq!(waiter.join().unwrap().unwrap_err(), LaneError::Closed);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.fake.stats_after_updates.lock().unwrap().is_empty(),
        "the stats call never ran"
    );
}

#[test]
fn a_notify_of_a_closed_lane_is_not_even_recorded_as_unanswered() {
    let rig = rig();
    rig.lane.close();

    rig.lane.notify(None, "changed");

    assert!(rig.fake.debugs.lock().unwrap().is_empty());
    assert!(rig.fake.warns.lock().unwrap().is_empty());
    assert!(rig.timers.delays().is_empty());
}

#[test]
fn a_native_task_panic_after_the_lane_closed_ends_nothing_twice() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.lane.close();
    assert_eq!(received.wait(2)[1], "ended 1 Disabled");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    rig.lane.native_task(id, TaskSignal::Panicked);

    assert_eq!(received.so_far().len(), 2, "no second end");
    assert!(marks(&rig).is_empty());
}

#[test]
fn an_activation_on_a_closed_lane_is_dropped_without_a_record() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.lane.close();

    let activated = ViewSessions::activate(
        &*rig.lane,
        id,
        1,
        "/c/h1",
        torchsnap_ui_kit::Slot::Primary,
        stamp(&rig.clock, 1),
    );

    assert!(activated.is_none());
    assert!(rig.fake.debugs.lock().unwrap().is_empty());
}

#[test]
fn a_stats_call_whose_caller_gave_up_before_it_started_never_runs() {
    let rig = rig_with(LaneConfig {
        start_wait: Duration::from_millis(50),
        answer_margin: Duration::from_secs(5),
        wake_floor: Duration::from_millis(50),
    });
    let release = hold_lane(&rig);

    let result = rig.lane.run_stats("late", WAIT_TIMEOUT);
    release.send(()).unwrap();
    rig.lane.enqueue(queued(action("marker")));

    assert_eq!(result.unwrap_err(), LaneError::NotStarted);
    rig.fake.wait_for_calls(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.fake.stats_after_updates.lock().unwrap().is_empty(),
        "the abandoned stats call ran"
    );
}

#[test]
fn a_panic_in_a_stats_call_answers_the_caller_and_the_next_job_still_runs() {
    let rig = rig();
    rig.fake.panic_in_stats.store(true, Ordering::SeqCst);

    let result = rig.lane.run_stats("item", WAIT_TIMEOUT);
    rig.lane.enqueue(queued(action("fine")));

    assert_eq!(result.unwrap_err(), LaneError::Panicked);
    assert_eq!(rig.fake.wait_for_calls(1), vec![vec![action("fine")]]);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
}

#[test]
fn a_stats_caller_that_gave_up_while_the_call_ran_is_written_down() {
    let rig = rig_with(LaneConfig {
        start_wait: Duration::from_secs(5),
        answer_margin: Duration::from_millis(50),
        wake_floor: Duration::from_millis(50),
    });
    let (entered, release) = rig.fake.hold_next_call();
    let lane = Arc::clone(&rig.lane);
    let waiter = thread::spawn(move || lane.run_stats("slow", Duration::from_millis(10)));
    entered
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the stats call is inside");
    let result = waiter.join().unwrap();
    release.send(()).unwrap();

    assert_eq!(result.unwrap_err(), LaneError::NoAnswer);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        *rig.fake.debugs.lock().unwrap(),
        ["a stats caller gave up before the answer"]
    );
}

#[test]
fn a_stats_caller_that_waits_gets_its_answer_and_no_record() {
    let rig = rig();

    assert_eq!(
        rig.lane.run_stats("item", WAIT_TIMEOUT).unwrap(),
        "stats of item"
    );

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.fake.debugs.lock().unwrap().is_empty());
}

#[test]
fn a_failed_call_whose_caller_gave_up_reaches_the_target_as_a_late_error() {
    let rig = rig_with(LaneConfig {
        start_wait: Duration::from_secs(5),
        answer_margin: Duration::from_millis(50),
        wake_floor: Duration::from_millis(50),
    });
    *rig.fake.fail_on.lock().unwrap() = Some(action("slow"));
    let (entered, release) = rig.fake.hold_next_call();
    let lane = Arc::clone(&rig.lane);
    let waiter =
        thread::spawn(move || lane.run_awaited(queued(action("slow")), Duration::from_millis(10)));
    entered
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the call is inside");
    let result = waiter.join().unwrap();
    release.send(()).unwrap();

    assert_eq!(result.unwrap_err(), LaneError::NoAnswer);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    let late = rig.fake.late.lock().unwrap();
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].0, vec![action("slow")]);
    assert!(
        late[0]
            .1
            .as_ref()
            .is_err_and(|message| message.contains("slow")),
        "{:?}",
        late[0].1
    );
}

#[test]
fn a_failed_call_answers_a_waiting_caller_with_the_error_and_no_late_answer() {
    let rig = rig();
    *rig.fake.fail_on.lock().unwrap() = Some(action("bad"));

    let result = rig.lane.run_awaited(queued(action("bad")), WAIT_TIMEOUT);

    assert!(matches!(result, Err(LaneError::Failed(_))), "{result:?}");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.fake.late.lock().unwrap().is_empty());
}

#[test]
fn a_close_during_settle_stops_the_wakes_and_the_settings_the_call_would_tell() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    rig.fake.sessions_to_wake.lock().unwrap().push(id);
    let lane = Arc::downgrade(&rig.lane);
    *rig.fake.on_settle.lock().unwrap() = Some(Box::new(move || {
        if let Some(lane) = lane.upgrade() {
            lane.close();
        }
    }));

    rig.lane.enqueue(queued(setting("units", "1")));

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(received.wait(2)[1], "ended 1 Disabled");
    assert_eq!(rig.fake.calls_so_far().len(), 1, "the gadget call ran");
    assert_eq!(
        rig.fake.order_so_far(),
        ["open:1", "gadget"],
        "the woken session got no call"
    );
    assert!(rig.timers.delays().is_empty());
}

#[test]
fn a_second_wake_while_the_floor_timer_waits_arms_no_second_timer() {
    let rig = rig();
    rig.fake.wakes_to_ask.store(2, Ordering::SeqCst);

    rig.lane
        .run_awaited(queued(action("a")), WAIT_TIMEOUT)
        .unwrap();
    rig.lane
        .run_awaited(queued(action("b")), WAIT_TIMEOUT)
        .unwrap();

    assert_eq!(rig.timers.delays(), vec![Duration::from_millis(50)]);
    rig.timers.fire_all();
    let calls = rig.fake.wait_for_calls(3);
    assert_eq!(calls[2], Vec::<Event>::new());
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.fake.calls_so_far().len(), 3, "one wake call");
}

#[test]
fn a_session_that_names_itself_twice_before_the_floor_gets_one_call() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.answer_sessions_with(waking(&[id.0]));
    rig.fake.answer_sessions_with(waking(&[id.0]));

    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    ViewSessions::send(&*rig.lane, id, query("b"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert_eq!(rig.timers.delays(), [Duration::from_millis(50)]);
    rig.timers.fire_all();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:1"), 3, "two queries and one wake");
}

#[test]
fn a_floor_timer_of_a_session_does_nothing_once_the_lane_closed() {
    let rig = rig();
    let (id, _received) = open_session(&rig);
    rig.fake.answer_sessions_with(waking(&[id.0]));
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(rig.timers.delays().len(), 1);

    rig.lane.close();
    rig.timers.fire_all();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(calls_of(&rig, "update:1"), 1);
}

#[test]
fn a_tick_timer_ends_when_the_lane_closed() {
    let rig = rig();
    rig.fake
        .answer_sessions_with(subscribing(vec![every("t", 500)]));
    open_session(&rig);
    assert_eq!(rig.timers.delays().len(), 1);

    rig.lane.close();
    rig.timers.fire_all();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(rig.timers.delays().is_empty(), "no new timer");
    assert!(updates_of(&rig).is_empty(), "no tick reached the view");
    // A timer job that was already running when the lane closed asks
    // the lane directly and is told to stop.
    assert!(!rig.lane.shared.tick_session(SessionId(1), "t"));
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(updates_of(&rig).is_empty());
}

#[test]
fn a_release_of_held_notifies_does_nothing_once_the_lane_closed() {
    let rig = rig();
    open_session(&rig);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    rig.lane.notify(None, "changed");
    assert_eq!(rig.timers.delays(), [NOTIFY_DELAY]);

    rig.lane.close();
    rig.clock.advance(NOTIFY_DELAY);
    rig.timers.fire_all();

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.timers.delays().is_empty(),
        "the hold is not armed again"
    );
    assert!(updates_of(&rig).is_empty());
}

#[test]
fn an_activation_of_a_painted_action_is_taken_and_reaches_the_view_as_an_action() {
    let rig = rig();
    let (id, received) = open_session(&rig);
    let view = crate::test_trees::view_tree(&serde_json::json!({ "div": { "children": [
        { "actionable": { "key": "result", "label": "4",
            "actions": { "primary": { "label": "Copy", "command": "go" } },
            "child": { "text": { "text": "4" } } } }
    ] } }));
    let path = "/#0/result".to_owned();
    rig.fake.answer_sessions_with(SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(view),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    });
    ViewSessions::send(&*rig.lane, id, query("a"), None);
    received.wait(2);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    let activated = ViewSessions::activate(
        &*rig.lane,
        id,
        1,
        &path,
        torchsnap_ui_kit::Slot::Primary,
        stamp(&rig.clock, 1),
    )
    .expect("the painted version holds the action");

    assert_eq!(activated.view, "list");
    assert_eq!(activated.item_key, None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        updates_of(&rig),
        [vec![query("a")], vec![UiEvent::Action("go".into())]]
    );
    assert!(rig.fake.debugs.lock().unwrap().is_empty(), "no drop record");
}

#[test]
fn each_kind_of_event_is_written_as_its_kind_and_its_identifying_part() {
    let text = |event: Event| event.to_string();

    assert_eq!(text(Event::Action("open:42".into())), "action open:42");
    assert_eq!(
        text(Event::SettingsAction("reset".into())),
        "settings-action reset"
    );
    assert_eq!(
        text(Event::Setting {
            key: "manual_token".into(),
            value: "abc".into()
        }),
        "setting manual_token=abc"
    );
    assert_eq!(text(Event::Shortcut("toggle".into())), "shortcut toggle");
    assert_eq!(text(Event::Completed(12)), "completed");
    assert_eq!(text(Event::Tick("refresh".into())), "tick refresh");
}

#[test]
fn an_event_is_written_as_it_is_with_a_url_and_a_secret_value() {
    assert_eq!(
        Event::Action("open https://u:pw@h.invalid/p?key=SECRET#f".into()).to_string(),
        "action open https://u:pw@h.invalid/p?key=SECRET#f"
    );
    assert_eq!(
        Event::Setting {
            key: "token".into(),
            value: "\"s3cret\"".into()
        }
        .to_string(),
        "setting token=\"s3cret\""
    );
}
