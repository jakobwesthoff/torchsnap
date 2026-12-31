// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Sessions that own requests, end to end
//
// Drives the `async-view-gadget` fixture, whose view starts requests from
// tasks, through a real instance, a real request table and a real lane
// whose clock and timers belong to the test. A session's task starts a
// request in a view call, the request finishes, and the lane queues the
// completion for that session. The tests look at what the host did with
// it: the tree and the effects of the call that heard of it, the stamp
// it carried, and what happened to the request when the session closed.
// =========================================================

use crate::runtime::wiring::InstanceWiring;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use torchsnap_gadget_manifest::test_support::gid;

use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;
use torchsnap_gadget_ui::Effect;

use crate::guest_lane::{
    GuestLane, GuestTarget, LaneLink, SlotLinks, SubscriptionSources, ViewTrees,
};
use torchsnap_base::console::Collector;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_services::caps::HttpCap;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::{
    OpenView, SessionId, UiEvent, ViewMessage, ViewSessions, ViewSink,
};

use super::WasmRuntime;
use super::clock::Clock;
use super::host::test_support::edit_caps;
use super::instance::WasmGadgetInstance;
use super::lane::{GadgetLane, LaneConfig, Timers};
use super::requests::{RequestTable, Stamp};
use super::state::GadgetState;
use crate::runtime::clock::FakeClock;

const WASM: &[u8] = include_bytes!("../../tests/fixtures/async-view-gadget/async_view_gadget.wasm");

const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// What the slot of a bridge does for its lane, as far as these tests see
/// it: it writes down what the lane asks of it.
#[derive(Default)]
struct TestLinks {
    failures: Mutex<Vec<String>>,
    /// The effects of the gadget scope's calls the host honoured.
    honoured: Mutex<Vec<Effect>>,
}

impl SlotLinks for TestLinks {
    fn guest_failed(&self, _instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error) {
        self.failures
            .lock()
            .expect("never poisoned")
            .push(format!("{error:#}"));
    }

    fn honour(
        &self,
        _stamp: Option<UserStamp>,
        _op: Option<torchsnap_base::console::OpId>,
        effects: Vec<Effect>,
    ) {
        self.honoured
            .lock()
            .expect("never poisoned")
            .extend(effects);
    }
}

type TimerJob = Box<dyn FnOnce() + Send>;

/// Timers that fire when the test says so.
#[derive(Default)]
struct HandTimers {
    jobs: Mutex<Vec<(Duration, TimerJob)>>,
}

impl HandTimers {
    fn delays(&self) -> Vec<Duration> {
        self.jobs
            .lock()
            .expect("never poisoned")
            .iter()
            .map(|(delay, _)| *delay)
            .collect()
    }

    fn fire_all(&self) {
        let jobs: Vec<_> = self
            .jobs
            .lock()
            .expect("never poisoned")
            .drain(..)
            .collect();
        for (_, job) in jobs {
            job();
        }
    }
}

impl Timers for HandTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> super::lane::TimerCancel {
        self.jobs.lock().expect("never poisoned").push((delay, job));
        super::lane::TimerCancel::none()
    }
}

struct Rig {
    _runtime: Arc<WasmRuntime>,
    _instance: Arc<WasmGadgetInstance>,
    lane: Arc<GuestLane>,
    table: Arc<RequestTable>,
    clock: Arc<FakeClock>,
    links: Arc<TestLinks>,
    timers: Arc<HandTimers>,
    collector: Collector,
    server: httpmock::MockServer,
}

fn rig() -> Rig {
    let runtime = WasmRuntime::new(crate::runtime::Compiler::InProcess)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(WASM);
    let mut state = GadgetState::default_for_test();
    edit_caps(&mut state, |caps| {
        caps.http = Some(Arc::new(HttpCap::open_to_private_addresses(vec![
            "*".into(),
        ])));
    });
    let clock = FakeClock::new();
    let link = Arc::new(LaneLink::default());
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        clock.clone(),
        {
            let link = Arc::clone(&link);
            move |completion| link.completed(completion)
        },
    ));
    let instance = Arc::new(
        runtime
            .instantiate(
                &gid("async-view-gadget"),
                &component,
                &quiet_console(),
                InstanceWiring {
                    requests: Arc::clone(&table),
                    ..InstanceWiring::quiet(state.caps().clone())
                },
            )
            .expect("instantiate the fixture"),
    );
    instance.enable().expect("the fixture enables");

    let collector = Collector::new(true);
    let links = Arc::new(TestLinks::default());
    let as_links: Arc<dyn SlotLinks> = Arc::clone(&links) as Arc<dyn SlotLinks>;
    let hand_timers = Arc::new(HandTimers::default());
    let timers: Arc<dyn Timers> = Arc::clone(&hand_timers) as Arc<dyn Timers>;
    let target = GuestTarget::new(
        Arc::clone(&instance),
        Arc::clone(&table),
        Arc::downgrade(&as_links),
        clock.clone(),
        collector.log(),
        SubscriptionSources {
            timers: Arc::clone(&timers),
            link: Arc::clone(&link),
            clipboard: None,
        },
        ViewTrees::new(gid("async-view-gadget")),
    );
    let lane: Arc<GuestLane> = Arc::new(GadgetLane::new_held(
        Arc::new(target),
        clock.clone(),
        timers,
        LaneConfig::default(),
        Arc::default(),
    ));
    link.bind(&lane);
    lane.open();
    Rig {
        _runtime: runtime,
        _instance: instance,
        lane,
        table,
        clock,
        links,
        timers: hand_timers,
        collector,
        server: httpmock::MockServer::start(),
    }
}

type Messages = UnboundedReceiver<ViewMessage>;

fn next(messages: &mut Messages) -> ViewMessage {
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(WAIT_TIMEOUT, messages.recv())
            .await
            .expect("a message comes")
            .expect("the lane keeps the channel open")
    })
}

/// The first message after `messages` that `wanted` accepts.
fn until(messages: &mut Messages, wanted: impl Fn(&ViewMessage) -> bool) -> ViewMessage {
    for _ in 0..20 {
        let message = next(messages);
        if wanted(&message) {
            return message;
        }
    }
    panic!("no message of the kind the test waits for came");
}

/// The texts a view's new tree shows; nothing for an update without one.
fn texts_of(message: &ViewMessage) -> Vec<String> {
    match message {
        ViewMessage::Update {
            tree: Some(tree), ..
        } => crate::test_trees::texts(&tree.tree),
        _ => Vec::new(),
    }
}

/// A new tree that shows `text`, the line the fixture reports its state in.
fn with_status(text: &'static str) -> impl Fn(&ViewMessage) -> bool {
    move |message| texts_of(message).iter().any(|shown| shown == text)
}

fn stamp(clock: &FakeClock, value: u64) -> Stamp {
    Stamp {
        value,
        user_event_at: clock.now(),
    }
}

fn open_request(argument: Option<&str>, stamp: Option<Stamp>) -> OpenView {
    OpenView {
        surface: Default::default(),
        view: "page".into(),
        argument: argument.map(str::to_owned),
        query: String::new(),
        stamp,
        rebuild: false,
        remembered: None,
    }
}

impl Rig {
    fn mock(&self, path: &str, status: u16) {
        self.server.mock(|when, then| {
            when.method(httpmock::Method::GET).path(path.to_owned());
            then.status(status);
        });
    }

    fn url(&self, path: &str) -> String {
        self.server.url(path)
    }

    /// Opens the view and waits for its first tree.
    fn open(&self, argument: Option<&str>, stamp: Option<Stamp>) -> (SessionId, Messages) {
        let (sink, mut messages): (ViewSink, Messages) = tokio::sync::mpsc::unbounded_channel();
        let id =
            ViewSessions::open(&*self.lane, open_request(argument, stamp), sink).expect("opens");
        let first = until(&mut messages, |message| !texts_of(message).is_empty());
        assert!(
            matches!(first, ViewMessage::Update { .. }),
            "the open's tree"
        );
        (id, messages)
    }

    fn act(&self, session: SessionId, message: serde_json::Value, stamp: Option<Stamp>) {
        ViewSessions::send(
            &*self.lane,
            session,
            UiEvent::Action(message.to_string()),
            stamp,
        )
        .expect("the session is open");
    }

    fn records(&self) -> Vec<String> {
        self.collector
            .records()
            .iter()
            .map(|record| record.message.clone())
            .collect()
    }
}

// =========================================================
// What a view's task starts and what comes back
// =========================================================

#[test]
fn a_view_task_fetches_and_its_message_reaches_the_view() {
    let rig = rig();
    rig.mock("/page", 200);
    let (session, mut messages) = rig.open(None, None);

    rig.act(session, json!({ "Fetch": rig.url("/page") }), None);

    let answered = until(&mut messages, with_status("http 200"));
    assert!(matches!(answered, ViewMessage::Update { .. }));
}

#[test]
fn a_task_returned_from_open_starts_inside_the_open_call() {
    let rig = rig();

    // A sleep an hour long stays pending, so the request is still there
    // when the open's tree arrives, whatever the timing.
    let (_session, _messages) = rig.open(Some("sleep:3600000"), None);

    assert_eq!(rig.table.open_requests(), 1, "the start was in the open");
}

#[test]
fn a_session_sleep_is_counted_against_the_session() {
    let rig = rig();
    let (session, mut messages) = rig.open(None, None);

    rig.act(session, json!({ "Sleeps": 17 }), None);

    until(&mut messages, with_status("sleep 16 rejected"));
    assert_eq!(
        rig.table.open_requests(),
        16,
        "sixteen sleeps run, the seventeenth was refused"
    );
}

#[test]
fn a_panicking_task_traps_the_call_and_reaches_the_slots_crash_path() {
    let rig = rig();
    let (session, mut messages) = rig.open(None, None);

    rig.act(session, json!("Panic"), None);

    let failed = until(&mut messages, |message| {
        matches!(
            message,
            ViewMessage::Update {
                failed: Some(_),
                ..
            }
        )
    });
    let ViewMessage::Update {
        failed: Some(text), ..
    } = failed
    else {
        unreachable!("matched above");
    };
    assert!(text.contains("ui.update"), "{text}");
    let failures = rig.links.failures.lock().expect("never poisoned").clone();
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].contains("ui.update"), "{failures:?}");
}

// =========================================================
// Close
// =========================================================

#[test]
fn closing_a_session_cancels_its_requests_even_when_its_close_never_runs() {
    let rig = rig();
    rig.server.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/slow");
        then.status(200).delay(Duration::from_secs(30));
    });
    let (session, mut messages) = rig.open(None, None);
    rig.act(session, json!({ "Fetch": rig.url("/slow") }), None);
    // The action's own call has to be over, so the task has started.
    until(&mut messages, |message| {
        matches!(message, ViewMessage::Update { .. })
    });
    assert_eq!(rig.table.open_requests(), 1);

    // The lane runs nothing more: the guest's close does not run before
    // the request is cancelled.
    rig.lane.hold();
    ViewSessions::close(&*rig.lane, session);

    assert_eq!(
        rig.table.open_requests(),
        0,
        "the host cancelled it at once"
    );
    rig.lane.open();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.links
            .failures
            .lock()
            .expect("never poisoned")
            .is_empty()
    );
}

// =========================================================
// Stamps and what a task's message may ask for
// =========================================================

#[test]
fn a_fetch_started_by_an_action_dismisses_when_it_completes_with_the_actions_stamp() {
    let rig = rig();
    rig.mock("/page", 200);
    let (session, mut messages) = rig.open(None, None);
    let stamp = stamp(&rig.clock, 7);

    rig.act(
        session,
        json!({ "FetchDismiss": rig.url("/page") }),
        Some(stamp),
    );

    let answered = until(
        &mut messages,
        |message| matches!(message, ViewMessage::Update { effects, .. } if !effects.is_empty()),
    );
    let ViewMessage::Update {
        effects,
        stamp: told,
        gadget_initiated,
        ..
    } = answered
    else {
        unreachable!("matched above");
    };
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(told, Some(stamp), "the completion lent the call its stamp");
    assert!(
        !gadget_initiated,
        "a completion that carries a user stamp is the user's change"
    );
}

#[test]
fn a_sleep_then_dismiss_in_a_call_without_user_events_is_dropped_with_a_record() {
    let rig = rig();
    let (session, mut messages) = rig.open(None, None);
    let stamp = stamp(&rig.clock, 7);

    rig.act(session, json!({ "SleepDismiss": 50 }), Some(stamp));

    let answered = until(&mut messages, |message| {
        matches!(message, ViewMessage::Update { stamp: None, entry, .. }
            if *entry == torchsnap_gadget_services::host_api::views::UpdateEntry::Update)
    });
    let ViewMessage::Update { effects, .. } = answered else {
        unreachable!("matched above");
    };
    assert_eq!(effects, [], "a sleep never lends a stamp");
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.records().iter().any(|line| line
            .contains("Dropped the dismiss effect of a view's update without a user event")),
        "{:?}",
        rig.records()
    );
}

#[test]
fn open_settings_after_a_task_is_dropped_with_a_record_though_the_call_is_stamped() {
    let rig = rig();
    rig.mock("/page", 200);
    let (session, mut messages) = rig.open(None, None);
    let stamp = stamp(&rig.clock, 7);

    rig.act(
        session,
        json!({ "FetchOpenSettings": rig.url("/page") }),
        Some(stamp),
    );

    let answered = until(&mut messages, |message| {
        matches!(
            message,
            ViewMessage::Update {
                stamp: Some(_),
                gadget_initiated: false,
                ..
            }
        ) && rig.lane.wait_idle(WAIT_TIMEOUT)
            && rig
                .records()
                .iter()
                .any(|line| line.contains("open-settings"))
    });
    let ViewMessage::Update { effects, .. } = answered else {
        unreachable!("matched above");
    };
    assert_eq!(
        effects,
        [],
        "the user's own keystroke is what opens Settings"
    );
}

#[test]
fn a_completion_after_the_stamp_expired_carries_no_stamp_and_its_select_is_dropped() {
    let rig = rig();
    rig.mock("/page", 200);
    let (session, mut messages) = rig.open(None, None);
    let old = stamp(&rig.clock, 7);
    rig.clock.advance(
        torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL + Duration::from_millis(1),
    );

    rig.act(
        session,
        json!({ "FetchSelect": [rig.url("/page"), "s2"] }),
        Some(old),
    );

    let answered = until(&mut messages, |message| {
        matches!(message, ViewMessage::Update { entry, stamp: None, .. }
            if *entry == torchsnap_gadget_services::host_api::views::UpdateEntry::Update)
            && rig.lane.wait_idle(WAIT_TIMEOUT)
            && rig
                .records()
                .iter()
                .any(|line| line.contains("Dropped the select effect"))
    });
    let ViewMessage::Update { effects, .. } = answered else {
        unreachable!("matched above");
    };
    assert_eq!(effects, []);
}

#[test]
fn a_request_started_in_a_call_whose_only_stamped_event_was_a_completion_carries_that_stamp() {
    let rig = rig();
    rig.mock("/page", 200);
    let (session, mut messages) = rig.open(None, None);
    let stamp = stamp(&rig.clock, 9);

    rig.act(
        session,
        json!({ "FetchThenFetch": rig.url("/page") }),
        Some(stamp),
    );

    let second = until(&mut messages, with_status("http 200"));
    let ViewMessage::Update { stamp: told, .. } = second else {
        unreachable!("matched above");
    };
    assert_eq!(
        told,
        Some(stamp),
        "the second request inherited the stamp of the first one's completion"
    );
}

#[test]
fn a_fetch_started_on_a_user_selection_inherits_its_stamp() {
    let rig = rig();
    rig.mock("/page", 200);
    let (session, mut messages) = rig.open(None, None);
    rig.act(session, json!({ "SelectFetches": rig.url("/page") }), None);
    let stamp = stamp(&rig.clock, 11);

    ViewSessions::send(
        &*rig.lane,
        session,
        UiEvent::Selected(Some(torchsnap_gadget_ui::Selection::new("rows", "s1"))),
        Some(stamp),
    )
    .expect("open");

    let answered = until(&mut messages, with_status("http 200"));
    let ViewMessage::Update { stamp: told, .. } = answered else {
        unreachable!("matched above");
    };
    assert_eq!(told, Some(stamp));
}

#[test]
fn a_task_of_the_open_the_user_asked_for_carries_the_opens_stamp_and_a_rebuilds_none() {
    let rig = rig();
    rig.mock("/boot", 200);
    let open_stamp = stamp(&rig.clock, 3);
    let (_user, mut user_messages) = rig.open(
        Some(&format!("fetch:{}", rig.url("/boot"))),
        Some(open_stamp),
    );
    let answered = until(&mut user_messages, with_status("http 200"));
    let ViewMessage::Update { stamp: told, .. } = answered else {
        unreachable!("matched above");
    };
    assert_eq!(told, Some(open_stamp));
}

#[test]
fn a_task_of_a_rebuild_has_no_stamp() {
    let rig = rig();
    rig.mock("/boot", 200);
    let (sink, mut messages): (ViewSink, Messages) = tokio::sync::mpsc::unbounded_channel();
    let mut request = open_request(Some(&format!("fetch:{}", rig.url("/boot"))), None);
    request.rebuild = true;
    ViewSessions::open(&*rig.lane, request, sink).expect("opens");

    let answered = until(&mut messages, with_status("http 200"));

    let ViewMessage::Update { stamp: told, .. } = answered else {
        unreachable!("matched above");
    };
    assert_eq!(told, None);
}

// =========================================================
// Wakes between owners
// =========================================================

use super::lane::{Event, Queued};

impl Rig {
    /// An action of the gadget scope, as a user's `{"Name":..}` would reach
    /// `Gadget::update`.
    fn gadget_acts(&self, message: serde_json::Value) {
        self.lane.enqueue(Queued {
            event: Event::Action(message.to_string()),
            stamp: None,
        });
    }
}

#[test]
fn a_gadget_task_that_wakes_a_session_gets_the_session_a_call_with_no_events() {
    let rig = rig();
    let (session, mut messages) = rig.open(None, None);
    rig.act(session, json!("WaitForGate"), None);
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    rig.gadget_acts(json!("OpenGate"));

    until(&mut messages, with_status("gate opened"));
}

#[test]
fn a_gadget_task_woken_by_a_closing_session_runs_in_the_next_gadget_call() {
    let rig = rig();
    let (session, _messages) = rig.open(None, None);
    rig.act(session, json!("HoldClose"), None);
    rig.gadget_acts(json!("WaitForClose"));
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert!(
        rig.links
            .honoured
            .lock()
            .expect("never poisoned")
            .is_empty()
    );

    ViewSessions::close(&*rig.lane, session);

    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        *rig.links.honoured.lock().expect("never poisoned"),
        [Effect::RerunQuery],
        "the gadget's task ran after the close dropped what it waited for"
    );
}

#[test]
fn two_owners_waking_each_other_with_no_request_between_are_paced_by_the_floor() {
    let rig = rig();
    let (session, _messages) = rig.open(None, None);
    rig.act(session, json!("Ping"), None);
    rig.gadget_acts(json!("Pong"));
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    rig.gadget_acts(json!("Kick"));
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));

    assert_eq!(
        rig.timers.delays(),
        [Duration::from_millis(50)],
        "the spin stopped at the floor after eight wakes"
    );
    rig.timers.fire_all();
    assert!(rig.lane.wait_idle(WAIT_TIMEOUT));
    assert_eq!(
        rig.timers.delays(),
        [Duration::from_millis(50)],
        "and goes on at that pace"
    );
}

// =========================================================
// The call after a close
// =========================================================

use super::lane::LaneTarget;

/// A target over the component `wasm`, with a table of its own, and what
/// has to outlive it.
fn target_over(wasm: &[u8], name: &str) -> (GuestTarget, Arc<WasmRuntime>, Arc<dyn SlotLinks>) {
    let runtime = WasmRuntime::new(crate::runtime::Compiler::InProcess)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(wasm);
    let state = GadgetState::default_for_test();
    let instance = Arc::new(
        runtime
            .instantiate(
                &gid(name),
                &component,
                &quiet_console(),
                InstanceWiring::quiet(state.caps().clone()),
            )
            .expect("instantiate the fixture"),
    );
    let clock = FakeClock::new();
    let link = Arc::new(LaneLink::default());
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        clock.clone(),
        |_| {},
    ));
    let links: Arc<dyn SlotLinks> = Arc::new(TestLinks::default());
    let target = GuestTarget::new(
        instance,
        table,
        Arc::downgrade(&links),
        clock,
        Collector::new(true).log(),
        SubscriptionSources {
            timers: Arc::new(HandTimers::default()),
            link,
            clipboard: None,
        },
        ViewTrees::new(gid(name)),
    );
    (target, runtime, links)
}

#[test]
fn only_a_component_with_gadget_events_wants_a_gadget_call_after_a_close() {
    let (with, _runtime, _links) = target_over(WASM, "async-view-gadget");
    let (without, _other_runtime, _other_links) = target_over(
        include_bytes!("../../tests/fixtures/lifecycle-only-gadget/lifecycle_only_gadget.wasm"),
        "lifecycle-only-gadget",
    );

    assert!(with.after_close());
    assert!(!without.after_close());
}
