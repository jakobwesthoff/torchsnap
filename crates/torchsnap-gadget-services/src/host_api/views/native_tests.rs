// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of `ViewHost`, and the test-only native view the lane's and the
//! host's tests open.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, View, ViewInfo, ui};

use super::testing::*;
use super::*;

fn host() -> (ViewHost<NotesView>, Arc<Notes>) {
    let notes = Notes::with(&["milk", "bread"]);
    (ViewHost::new(Arc::clone(&notes)), notes)
}

/// The tree as the host takes it.
fn valid(tree: &torchsnap_gadget_ui::wire::TreeJson) -> ui::Primitive<String> {
    use torchsnap_gadget_ui_host::FromWire as _;
    ui::Primitive::from_wire(
        tree,
        torchsnap_gadget_ui_host::Root::View,
        &torchsnap_gadget_ui_host::model::Caps::HOST,
    )
    .unwrap_or_else(|refusal| panic!("the host refuses the tree: {refusal}"))
}

/// The keys of the rows and cells of a tree, in order.
fn keys(tree: &torchsnap_gadget_ui::wire::TreeJson) -> Vec<String> {
    torchsnap_gadget_ui_host::index::index(&valid(tree))
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .map(|actionable| actionable.key.to_owned())
        .collect()
}

const ONE: SessionId = SessionId(1);

#[test]
fn a_view_host_describes_its_view() {
    let (host, _) = host();
    assert_eq!(
        host.describe(),
        [ViewInfo::new("notes", Some("nn ".into()), true)]
    );
}

#[test]
fn open_builds_the_first_tree_and_refuses_another_view_or_a_failed_open() {
    let (host, notes) = host();
    let opened = host.open(ONE, &request("notes", "mi")).expect("opens");
    assert_eq!(keys(&opened.tree.expect("the first tree")), ["milk"]);
    assert_eq!(notes.take_log(), ["open:mi", "view"]);

    assert_eq!(
        host.open(SessionId(2), &request("other", ""))
            .err()
            .as_deref(),
        Some("the gadget has no view \"other\"")
    );
    let mut refused = request("notes", "");
    refused.argument = Some("refuse".into());
    assert_eq!(
        host.open(SessionId(3), &refused).err().as_deref(),
        Some("cannot open")
    );
    assert!(
        host.update(SessionId(3), &[], &HostView::default())
            .is_err(),
        "a refused open leaves no session"
    );
    assert!(host.open(ONE, &request("notes", "")).is_err(), "open twice");
}

#[test]
fn update_runs_once_per_event_in_order_then_view_once() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    notes.take_log();

    let reply = host
        .update(
            ONE,
            &[
                UiEvent::Query("b".into()),
                action(&NotesMsg::Add("butter".into())),
                UiEvent::Selected(Some(torchsnap_gadget_ui::Selection::new("rows", "bread"))),
            ],
            &HostView::default(),
        )
        .expect("updates");

    assert_eq!(
        notes.take_log(),
        [
            "update:Query(\"b\")",
            "update:Msg(Add(\"butter\"))",
            "update:Selected { stop_key_path: Some(\"rows\"), key: Some(\"bread\") }",
            "view"
        ]
    );
    assert_eq!(keys(&reply.tree.expect("a new tree")), ["bread", "butter"]);
}

#[test]
fn an_unchanged_tree_is_sent_as_none_and_resend_sends_it_again() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");

    let same = host
        .update(ONE, &[action(&NotesMsg::Listen)], &HostView::default())
        .expect("updates");
    assert!(same.tree.is_none());
    let again = host.update(ONE, &[], &resend()).expect("updates");
    assert!(again.tree.is_some(), "resend");
}

#[test]
fn the_subscriptions_leave_the_view_with_their_keys() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let reply = host
        .update(ONE, &[action(&NotesMsg::Listen)], &HostView::default())
        .expect("updates");
    assert_eq!(
        reply.subscriptions,
        [
            ViewSubscription::Every {
                key: "tick".into(),
                milliseconds: 250,
                placement: torchsnap_gadget_ui::TimerPlacement::Spread,
            },
            ViewSubscription::Selection,
            ViewSubscription::Setting("theme".into())
        ]
    );
}

#[test]
fn a_tick_reaches_the_view_as_its_timer_message_and_a_stale_one_is_dropped() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    host.update(ONE, &[UiEvent::Tick("tick".into())], &HostView::default())
        .expect("updates");
    host.update(ONE, &[action(&NotesMsg::Listen)], &HostView::default())
        .expect("updates");
    let log = notes.take_log();
    assert!(
        !log.contains(&"update:Msg(Tick)".to_owned()),
        "a tick before the subscription is dropped: {log:?}"
    );

    host.update(ONE, &[UiEvent::Tick("tick".into())], &HostView::default())
        .expect("updates");
    assert_eq!(notes.take_log(), ["update:Msg(Tick)", "view"]);
}

#[test]
fn a_setting_change_reaches_the_view_with_its_json_value() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    notes.take_log();
    let reply = host
        .update(
            ONE,
            &[
                UiEvent::Setting {
                    key: "theme".into(),
                    value: "\"dark\"".into(),
                },
                UiEvent::Setting {
                    key: "theme".into(),
                    value: "not json".into(),
                },
            ],
            &HostView::default(),
        )
        .expect("updates");
    assert_eq!(
        notes.take_log(),
        [
            "update:SettingChanged { key: \"theme\", value: String(\"dark\") }",
            "view"
        ]
    );
    assert_eq!(reply.warnings.len(), 1, "{:?}", reply.warnings);
}

#[test]
fn an_undecodable_action_or_notify_is_dropped_with_a_warning() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    notes.take_log();
    let reply = host
        .update(
            ONE,
            &[
                UiEvent::Action("not json".into()),
                UiEvent::Message("{}".into()),
            ],
            &HostView::default(),
        )
        .expect("updates");
    assert_eq!(notes.take_log(), ["view"]);
    assert_eq!(reply.warnings.len(), 2, "{:?}", reply.warnings);
}

#[test]
fn a_notify_reaches_only_its_own_view() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    notes.take_log();
    let envelope = |view: &str| {
        UiEvent::Message(serde_json::json!({ "view": view, "message": "Changed" }).to_string())
    };
    let reply = host
        .update(
            ONE,
            &[envelope("other"), envelope("notes")],
            &HostView::default(),
        )
        .expect("updates");
    assert_eq!(notes.take_log(), ["update:Msg(Changed)", "view"]);
    assert!(reply.warnings.is_empty(), "{:?}", reply.warnings);
}

// ----- tasks -----

const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// What the host's tasks told the lane, in order.
type Signals = std::sync::mpsc::Receiver<(SessionId, TaskSignal)>;

fn watching(host: &ViewHost<NotesView>) -> Signals {
    let (sender, receiver) = std::sync::mpsc::channel();
    let sender = Mutex::new(sender);
    host.bind_tasks(Arc::new(move |session, signal| {
        sender
            .lock()
            .unwrap()
            .send((session, signal))
            .expect("the test listens");
    }));
    receiver
}

/// The task was dropped: its guard, held across its await, is gone.
fn assert_dropped(planned: &PlannedTask) {
    assert_eq!(
        planned.dropped.recv_timeout(WAIT_TIMEOUT),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the task was dropped"
    );
}

fn done(signals: &Signals) -> u64 {
    match signals.recv_timeout(WAIT_TIMEOUT).expect("a task reports") {
        (ONE, TaskSignal::Done(task)) => task,
        other => panic!("a finished task, got {other:?}"),
    }
}

fn hold(host: &ViewHost<NotesView>, key: &str) {
    host.update(
        ONE,
        &[action(&NotesMsg::Hold(key.into()))],
        &HostView::default(),
    )
    .expect("updates");
}

fn hear(host: &ViewHost<NotesView>, task: u64) -> NativeReply {
    host.update_events(ONE, &[NativeEvent::TaskDone(task)], &HostView::default())
        .expect("updates")
}

fn tasks_host() -> (ViewHost<NotesView>, Arc<Notes>, Signals) {
    let (host, notes) = host();
    let signals = watching(&host);
    host.open(ONE, &request("notes", "")).expect("opens");
    notes.take_log();
    (host, notes, signals)
}

#[test]
fn a_native_task_message_reaches_update_in_completion_order() {
    let (host, notes, signals) = tasks_host();
    let first = notes.plan_task(NotesMsg::Add("first".into()));
    let second = notes.plan_task(NotesMsg::Add("second".into()));
    hold(&host, "one");
    hold(&host, "two");
    notes.take_log();

    second.release.send(()).unwrap();
    let second_done = done(&signals);
    first.release.send(()).unwrap();
    let first_done = done(&signals);
    host.update_events(
        ONE,
        &[
            NativeEvent::TaskDone(second_done),
            NativeEvent::TaskDone(first_done),
        ],
        &HostView::default(),
    )
    .expect("updates");

    assert_eq!(
        notes.take_log(),
        [
            "update:Msg(Add(\"second\"))",
            "update:Msg(Add(\"first\"))",
            "view"
        ],
        "the order the lane queued them, one view per call"
    );
}

#[test]
fn a_task_output_nobody_holds_is_dropped() {
    let (host, notes, _signals) = tasks_host();

    let reply = hear(&host, 4_711);

    assert!(reply.warnings.is_empty(), "{:?}", reply.warnings);
    assert_eq!(notes.take_log(), ["view"], "no message reached the view");
}

#[test]
fn a_replaced_key_aborts_the_first_task_and_drops_its_output() {
    let (host, notes, signals) = tasks_host();
    let first = notes.plan_task(NotesMsg::Add("first".into()));
    let second = notes.plan_task(NotesMsg::Add("second".into()));
    hold(&host, "k");
    first
        .started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");

    hold(&host, "k");

    assert_dropped(&first);
    drop(first.release);
    second.release.send(()).unwrap();
    let task = done(&signals);
    notes.take_log();
    hear(&host, task);
    assert_eq!(
        notes.take_log(),
        ["update:Msg(Add(\"second\"))", "view"],
        "only the second task's message arrived"
    );
}

#[test]
fn a_replaced_task_whose_output_waited_never_delivers() {
    let (host, notes, signals) = tasks_host();
    let first = notes.plan_task(NotesMsg::Add("first".into()));
    hold(&host, "k");
    first.release.send(()).unwrap();
    let finished = done(&signals);
    let _second = notes.plan_task(NotesMsg::Add("second".into()));

    hold(&host, "k");
    notes.take_log();
    hear(&host, finished);

    assert_eq!(
        notes.take_log(),
        ["view"],
        "the replaced task never delivers"
    );
}

#[test]
fn a_cancelled_task_whose_output_waited_never_delivers() {
    let (host, notes, signals) = tasks_host();
    let first = notes.plan_task(NotesMsg::Add("first".into()));
    hold(&host, "k");
    first.release.send(()).unwrap();
    let finished = done(&signals);

    host.update(
        ONE,
        &[action(&NotesMsg::Stop("k".into()))],
        &HostView::default(),
    )
    .expect("updates");
    notes.take_log();
    hear(&host, finished);

    assert_eq!(notes.take_log(), ["view"]);
}

#[test]
fn a_cancelled_task_is_dropped() {
    let (host, notes, _signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    hold(&host, "k");
    planned
        .started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");

    host.update(
        ONE,
        &[action(&NotesMsg::Stop("k".into()))],
        &HostView::default(),
    )
    .expect("updates");

    assert_dropped(&planned);
}

#[test]
fn closing_a_native_session_aborts_its_tasks() {
    let (host, notes, _signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    hold(&host, "k");
    planned
        .started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");

    host.close(ONE);

    assert_dropped(&planned);
}

#[test]
fn a_panicking_update_still_aborts_the_sessions_tasks() {
    let (host, notes, _signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    hold(&host, "k");
    planned
        .started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        host.update(ONE, &[action(&NotesMsg::Panic)], &HostView::default())
    }));
    assert!(panicked.is_err());

    host.close(ONE);

    assert_dropped(&planned);
}

#[test]
fn abort_tasks_stops_the_tasks_of_every_session() {
    let (host, notes, _signals) = tasks_host();
    host.open(SessionId(2), &request("notes", ""))
        .expect("opens");
    let one = notes.plan_task(NotesMsg::Tick);
    let two = notes.plan_task(NotesMsg::Tick);
    hold(&host, "k");
    host.update(
        SessionId(2),
        &[action(&NotesMsg::Hold("k".into()))],
        &HostView::default(),
    )
    .expect("updates");
    one.started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");
    two.started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");

    host.abort_tasks();

    assert_dropped(&one);
    assert_dropped(&two);
}

#[test]
fn a_native_task_panic_tells_the_lane() {
    let (host, notes, signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    host.update(
        ONE,
        &[action(&NotesMsg::Boom("boom".into()))],
        &HostView::default(),
    )
    .expect("updates");

    planned.release.send(()).unwrap();

    assert_eq!(
        signals
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the panic is reported"),
        (ONE, TaskSignal::Panicked)
    );
}

#[test]
fn a_native_run_error_is_a_warning_naming_its_key() {
    let (host, _notes, signals) = tasks_host();

    host.update(
        ONE,
        &[action(&NotesMsg::RunFails("sync".into()))],
        &HostView::default(),
    )
    .expect("updates");

    match signals
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the error is reported")
    {
        (ONE, TaskSignal::Warning(text)) => {
            assert!(
                text.contains("sync") && text.contains("the work failed"),
                "{text}"
            );
        }
        other => panic!("a warning, got {other:?}"),
    }
}

#[test]
fn effects_come_back_in_order() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let reply = host
        .update(ONE, &[action(&NotesMsg::Dismiss)], &HostView::default())
        .expect("updates");
    assert_eq!(reply.effects, [Effect::Dismiss]);
}

#[test]
fn a_panic_in_update_leaves_no_session_behind() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        host.update(ONE, &[action(&NotesMsg::Panic)], &HostView::default())
    }));
    assert!(panicked.is_err());
    assert_eq!(
        host.update(ONE, &[], &HostView::default()).err().as_deref(),
        Some("no session 1 is open")
    );
    host.open(SessionId(2), &request("notes", ""))
        .expect("the map is not poisoned");
}

#[test]
fn close_hands_the_model_to_the_views_close() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    notes.take_log();
    host.close(ONE);
    host.close(ONE);
    assert_eq!(notes.take_log(), ["close"]);
    assert!(host.update(ONE, &[], &HostView::default()).is_err());
}

/// What a bound notify was called with.
type Notified = (Option<SessionId>, String);

#[test]
fn notify_all_goes_to_the_bound_notify_in_the_views_envelope() {
    let (host, _) = host();
    host.notify_all(&NotesMsg::Changed);

    let sent: Arc<Mutex<Vec<Notified>>> = Arc::default();
    let into = Arc::clone(&sent);
    host.bind(Arc::new(move |session, text| {
        into.lock().unwrap().push((session, text.to_owned()));
    }));
    host.notify_all(&NotesMsg::Changed);

    let sent = sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "nothing before the bind");
    assert_eq!(sent[0].0, None);
    let envelope: serde_json::Value = serde_json::from_str(&sent[0].1).expect("JSON");
    assert_eq!(
        envelope,
        serde_json::json!({ "view": "notes", "message": "Changed" })
    );
}

// ----- the excerpt ------------------------------------------------------------

/// A row of a list of letters, keyed by the letter.
fn letter_row(letter: &str) -> ui::Primitive<NotesMsg> {
    ui::list_entry(ui::ListEntry::new(letter, ui::Line::sanitized(letter)))
}

/// A list keyed `letters` of one row per letter.
fn letter_list(letters: &[String]) -> ui::Primitive<NotesMsg> {
    ui::list(ui::List::new(
        "letters",
        ui::Line::sanitized("Letters"),
        letters
            .iter()
            .map(|letter| letter_row(letter))
            .collect::<Vec<_>>(),
    ))
}

/// A native view of 10 000 letters, for the excerpt the host asks for.
struct Shelf {
    letters: Vec<String>,
}

impl View for Shelf {
    const NAME: &'static str = "shelf";
    type Context = Notes;
    type Msg = NotesMsg;

    fn open(_notes: &Notes, _request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
        Ok((
            Shelf {
                letters: (0..10_000).map(|n| format!("l{n}")).collect(),
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _notes: &Notes, _event: Event<NotesMsg>) -> Cmd<NotesMsg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<NotesMsg> {
        letter_list(&self.letters)
    }
}

/// The offset of the list of letters a tree carries.
fn offset(tree: &torchsnap_gadget_ui::wire::TreeJson) -> u32 {
    torchsnap_gadget_ui_host::index::index(&valid(tree))
        .collections
        .iter()
        .find(|collection| collection.key_path == "letters")
        .map_or(0, |collection| collection.offset)
}

fn shown(start: u32, count: u32) -> HostView {
    HostView {
        excerpts: vec![crate::host_api::views::CollectionExcerpt {
            key_path: "letters".into(),
            start,
            count,
            selected: None,
            visible: start..start + 8,
        }],
        ..HostView::default()
    }
}

#[test]
fn a_native_view_builds_the_excerpt_the_host_shows_and_keeps_it_on_a_tick() {
    let host: ViewHost<Shelf> = ViewHost::new(Notes::with(&[]));
    host.open(ONE, &request("shelf", "")).expect("opens");
    let scrolled = host.update(ONE, &[], &shown(5_000, 60)).expect("updates");
    let tree = scrolled.tree.expect("the excerpt moved");
    assert_eq!(offset(&tree), 5_000);
    assert_eq!(keys(&tree).len(), 60);

    let ticked = host
        .update(ONE, &[UiEvent::Tick("t".into())], &shown(5_000, 60))
        .expect("updates");
    assert!(ticked.tree.is_none(), "the same excerpt, the same tree");
}

#[test]
fn a_native_view_opens_around_the_remembered_key() {
    let host: ViewHost<Shelf> = ViewHost::new(Notes::with(&[]));
    let mut open = request("shelf", "");
    open.remembered = Some(crate::host_api::views::RememberedItem {
        key_path: "letters".into(),
        key: "l7000".into(),
    });
    let opened = host.open(ONE, &open).expect("opens");
    let tree = opened.tree.expect("the first tree");
    assert_eq!(offset(&tree), 6_975);
    assert!(keys(&tree).contains(&"l7000".to_owned()));
}

#[test]
fn a_native_view_names_the_bytes_of_its_images() {
    struct Shot;
    impl View for Shot {
        const NAME: &'static str = "shot";
        type Context = Notes;
        type Msg = NotesMsg;
        fn open(_notes: &Notes, _request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
            Ok((Shot, Cmd::none()))
        }
        fn update(&mut self, _notes: &Notes, _event: Event<NotesMsg>) -> Cmd<NotesMsg> {
            Cmd::none()
        }
        /// A shot by key with bytes, one by key without, and a file of
        /// the package.
        fn view(&self) -> ui::Primitive<NotesMsg> {
            use ui::primitives::{Alt, DivProps, ImageProps, ImageSource};
            let image = |source: ImageSource| {
                ui::Primitive::from(ImageProps {
                    source,
                    alt: Alt::Decorative,
                    fit: ui::tokens::ImageFit::default(),
                })
            };
            ui::Primitive::from(DivProps {
                children: vec![
                    image(ImageSource::Key("shot".into())),
                    image(ImageSource::Key("gone".into())),
                    image(ImageSource::Asset("a.png".into())),
                    image(ImageSource::Key("shot".into())),
                ],
                ..DivProps::default()
            })
        }

        fn image(&self, key: &str) -> Option<Arc<[u8]>> {
            (key == "shot").then(|| Arc::from(vec![1u8, 2, 3]))
        }
    }
    let host: ViewHost<Shot> = ViewHost::new(Notes::with(&[]));
    let opened = host.open(ONE, &request("shot", "")).expect("opens");
    let images: Vec<(&str, &[u8])> = opened
        .images
        .iter()
        .map(|(key, bytes)| (key.as_str(), &**bytes))
        .collect();
    assert_eq!(
        images,
        [("shot", &[1u8, 2, 3][..])],
        "once, and only with bytes"
    );
}

// ----- the trait's defaults ---------------------------------------------------

/// A view host that implements only the required calls of `ErasedUi`, so
/// the trait's own `update_events`, `bind_tasks` and `abort_tasks` run.
#[derive(Default)]
struct Plain {
    updates: Mutex<Vec<Vec<UiEvent>>>,
}

impl ErasedUi for Plain {
    fn describe(&self) -> Vec<ViewInfo> {
        Vec::new()
    }

    fn open(&self, _session: SessionId, _request: &OpenView) -> Result<NativeReply, String> {
        Ok(NativeReply::default())
    }

    fn update(
        &self,
        _session: SessionId,
        events: &[UiEvent],
        _host: &HostView,
    ) -> Result<NativeReply, String> {
        self.updates.lock().unwrap().push(events.to_vec());
        Ok(NativeReply::default())
    }

    fn close(&self, _session: SessionId) {}

    fn bind(&self, _notify: Notify) {}
}

#[test]
fn a_host_without_tasks_hears_the_launchers_events_in_their_order() {
    let plain = Plain::default();

    plain
        .update_events(
            ONE,
            &[
                NativeEvent::Ui(UiEvent::Query("b".into())),
                NativeEvent::TaskDone(3),
                NativeEvent::Ui(UiEvent::Selected(None)),
                NativeEvent::TaskDone(4),
            ],
            &HostView::default(),
        )
        .expect("updates");

    assert_eq!(
        *plain.updates.lock().unwrap(),
        [vec![UiEvent::Query("b".into()), UiEvent::Selected(None)]],
        "one call with the launcher's events only"
    );
}

#[test]
fn a_host_without_tasks_ignores_the_task_hooks() {
    let plain = Plain::default();
    let (sender, signals) = std::sync::mpsc::channel();
    let sender = Mutex::new(sender);
    plain.bind_tasks(Arc::new(move |session, signal| {
        sender.lock().unwrap().send((session, signal)).unwrap();
    }));

    plain.abort_tasks();

    assert!(signals.try_recv().is_err(), "nothing reports to the sink");
    assert!(plain.updates.lock().unwrap().is_empty());
}

// ----- run tasks --------------------------------------------------------------

#[test]
fn a_run_task_that_panics_tells_the_lane() {
    let (host, notes, signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    host.update(
        ONE,
        &[action(&NotesMsg::RunBoom("boom".into()))],
        &HostView::default(),
    )
    .expect("updates");

    planned.release.send(()).unwrap();

    assert_eq!(
        signals
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the panic is reported"),
        (ONE, TaskSignal::Panicked)
    );
}

#[test]
fn a_run_task_that_succeeds_reports_nothing_and_leaves_its_key_free() {
    let (host, notes, signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    hold_run(&host, "k");
    planned.release.send(()).unwrap();
    assert_eq!(
        planned.dropped.recv_timeout(WAIT_TIMEOUT),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the task ran to its end"
    );

    // The next failure under another key arrives first and alone: the
    // finished task said nothing.
    host.update(
        ONE,
        &[action(&NotesMsg::RunFails("after".into()))],
        &HostView::default(),
    )
    .expect("updates");
    match signals
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the error is reported")
    {
        (ONE, TaskSignal::Warning(text)) => assert!(text.contains("after"), "{text}"),
        other => panic!("the warning of the later task, got {other:?}"),
    }
    assert!(signals.try_recv().is_err(), "{:?}", signals.try_recv());
}

#[test]
fn a_cancelled_run_task_is_dropped_and_reports_nothing() {
    let (host, notes, signals) = tasks_host();
    let planned = notes.plan_task(NotesMsg::Tick);
    hold_run(&host, "k");
    planned
        .started
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the task started");

    host.update(
        ONE,
        &[action(&NotesMsg::Stop("k".into()))],
        &HostView::default(),
    )
    .expect("updates");
    assert_dropped(&planned);

    host.update(
        ONE,
        &[action(&NotesMsg::RunFails("after".into()))],
        &HostView::default(),
    )
    .expect("updates");
    match signals
        .recv_timeout(WAIT_TIMEOUT)
        .expect("the error is reported")
    {
        (ONE, TaskSignal::Warning(text)) => assert!(text.contains("after"), "{text}"),
        other => panic!("the warning of the later task, got {other:?}"),
    }
    assert!(signals.try_recv().is_err(), "{:?}", signals.try_recv());
}

fn hold_run(host: &ViewHost<NotesView>, key: &str) {
    host.update(
        ONE,
        &[action(&NotesMsg::RunHold(key.into()))],
        &HostView::default(),
    )
    .expect("updates");
}

// ----- ticks, selection, the node budget and trees that do not encode ----------

#[test]
fn a_tick_of_another_key_than_the_subscribed_timers_is_dropped() {
    let (host, notes) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    host.update(ONE, &[action(&NotesMsg::Listen)], &HostView::default())
        .expect("updates");
    notes.take_log();

    host.update(ONE, &[UiEvent::Tick("other".into())], &HostView::default())
        .expect("updates");

    assert_eq!(
        notes.take_log(),
        ["view"],
        "the view subscribed `tick`, not `other`"
    );
}

/// A view of 10 000 letters whose `Add` message selects the letter it names.
struct Jumper {
    letters: Vec<String>,
}

impl View for Jumper {
    const NAME: &'static str = "jumper";
    type Context = Notes;
    type Msg = NotesMsg;

    fn open(_notes: &Notes, _request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
        Ok((
            Jumper {
                letters: (0..10_000).map(|n| format!("l{n}")).collect(),
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _notes: &Notes, event: Event<NotesMsg>) -> Cmd<NotesMsg> {
        match event {
            Event::Msg(NotesMsg::Add(key)) => Cmd::select(key),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<NotesMsg> {
        letter_list(&self.letters)
    }
}

#[test]
fn a_select_effect_moves_the_excerpt_to_its_key() {
    let host: ViewHost<Jumper> = ViewHost::new(Notes::with(&[]));
    host.open(ONE, &request("jumper", "")).expect("opens");

    let reply = host
        .update(
            ONE,
            &[action(&NotesMsg::Add("l7000".into()))],
            &shown(0, 60),
        )
        .expect("updates");

    assert_eq!(reply.effects, [Effect::Select("l7000".into())]);
    let tree = reply.tree.expect("the excerpt moved");
    assert_eq!(offset(&tree), 6_970, "the key at the middle of 60 items");
    assert!(keys(&tree).contains(&"l7000".to_owned()));
}

/// A view with `others` texts beside a list of 5 000 letters.
struct Crowded {
    others: usize,
    letters: Vec<String>,
}

impl View for Crowded {
    const NAME: &'static str = "crowded";
    type Context = Notes;
    type Msg = NotesMsg;

    fn open(_notes: &Notes, request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
        Ok((
            Crowded {
                others: request
                    .query
                    .parse()
                    .map_err(|error| format!("a number: {error}"))?,
                letters: (0..5_000).map(|n| format!("l{n}")).collect(),
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _notes: &Notes, _event: Event<NotesMsg>) -> Cmd<NotesMsg> {
        Cmd::none()
    }

    /// The texts in divs of at most 256, the children a container may
    /// hold, above the list.
    fn view(&self) -> ui::Primitive<NotesMsg> {
        use ui::primitives::{DivProps, TextProps};
        let div = |children| {
            ui::Primitive::from(DivProps {
                children,
                ..DivProps::default()
            })
        };
        let mut texts = (0..self.others).map(|n| {
            ui::Primitive::from(TextProps {
                text: ui::Block::sanitized(&format!("line {n}")),
                ..TextProps::default()
            })
        });
        let mut groups = Vec::new();
        loop {
            let group: Vec<_> = texts.by_ref().take(256).collect();
            if group.is_empty() {
                break;
            }
            groups.push(div(group));
        }
        div(vec![div(groups), letter_list(&self.letters)])
    }
}

/// A tree over the node cap is built once and goes as it is, for the
/// host's check to refuse; the view's warnings name its node count (F22).
#[test]
fn a_tree_over_the_node_cap_goes_once_and_is_warned_of() {
    use torchsnap_gadget_ui::limits::MAX_TREE_NODES;
    let host: ViewHost<Crowded> = ViewHost::new(Notes::with(&[]));
    // With no ask from the host the first excerpt takes as many rows as fit
    // the excerpt's node budget, and beside 1 500 texts the tree is over the
    // cap.
    let reply = host.open(ONE, &request("crowded", "1500")).expect("opens");
    // The host's check refuses the tree, so it is read without one.
    let crowded: ui::Primitive<String> =
        serde_json::from_str(reply.tree.as_ref().expect("a tree").as_str())
            .expect("the tree decodes");
    let row = letter_row("l0").node_count();
    let budgeted = torchsnap_gadget_ui::excerpt::MAX_EXCERPT_NODES as usize / row;
    let rows = torchsnap_gadget_ui_host::index::index(&crowded)
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .count();
    assert_eq!(rows, budgeted, "the excerpt keeps its budget");
    assert!(crowded.node_count() > MAX_TREE_NODES);
    let counted = format!(
        "has {} nodes, over the {MAX_TREE_NODES} the host takes",
        crowded.node_count()
    );
    assert!(
        reply
            .warnings
            .iter()
            .any(|warning| warning.contains(&counted)),
        "{:?}",
        reply.warnings
    );
}

/// A message whose encoding always fails.
#[derive(Debug, Clone, Deserialize)]
struct Unencodable;

impl Serialize for Unencodable {
    fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("this message does not encode"))
    }
}

struct Stubborn;

impl View for Stubborn {
    const NAME: &'static str = "stubborn";
    type Context = Notes;
    type Msg = Unencodable;

    fn open(_notes: &Notes, _request: OpenRequest) -> Result<(Self, Cmd<Unencodable>), String> {
        Ok((Stubborn, Cmd::none()))
    }

    fn update(&mut self, _notes: &Notes, _event: Event<Unencodable>) -> Cmd<Unencodable> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<Unencodable> {
        ui::list_entry(ui::ListEntry {
            actions: ui::Actions::new().primary("Go", Unencodable),
            ..ui::ListEntry::new("a", ui::Line::sanitized("a"))
        })
    }
}

#[test]
fn a_tree_whose_message_does_not_encode_is_not_sent_and_the_open_says_why() {
    let host: ViewHost<Stubborn> = ViewHost::new(Notes::with(&[]));

    let reply = host
        .open(ONE, &request("stubborn", ""))
        .expect("the open itself works");

    assert!(reply.tree.is_none(), "no tree goes out");
    assert!(reply.images.is_empty());
    assert_eq!(reply.warnings.len(), 1, "{:?}", reply.warnings);
    assert!(
        reply.warnings[0].starts_with("The tree of the view stubborn is not sent: ")
            && reply.warnings[0].contains("this message does not encode"),
        "{}",
        reply.warnings[0]
    );
    let again = host
        .update(ONE, &[], &HostView::default())
        .expect("the session is open");
    assert!(again.tree.is_none());
    assert_eq!(again.warnings.len(), 1, "{:?}", again.warnings);
}
