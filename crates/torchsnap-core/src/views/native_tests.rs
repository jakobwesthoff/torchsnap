// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of `ViewHost`, and the test-only native view the lane's and the
//! host's tests open.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, Sub, View, ViewInfo, ui};

use super::*;

/// What the notes view shares with its gadget: the notes, and the log of
/// every call the view's code made.
#[derive(Default)]
pub(crate) struct Notes {
    pub(crate) notes: Mutex<Vec<String>>,
    pub(crate) log: Arc<Mutex<Vec<String>>>,
    /// Holds the next `update`: it says it entered on the sender and runs
    /// on once the receiver hears the release.
    held: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

impl Notes {
    pub(crate) fn with(notes: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            notes: Mutex::new(notes.iter().map(|note| (*note).to_owned()).collect()),
            log: Arc::default(),
            held: Mutex::default(),
        })
    }

    /// Holds the view's next `update` until the returned sender releases
    /// it; the returned receiver hears when it entered.
    pub(crate) fn hold_next_update(
        &self,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (entered, has_entered) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        *self.held.lock().unwrap() = Some((entered, released));
        (has_entered, release)
    }

    /// The log so far, emptied.
    pub(crate) fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

/// A list of the notes that contain the query.
pub(crate) struct NotesView {
    query: String,
    notes: Vec<String>,
    ticking: bool,
    log: Arc<Mutex<Vec<String>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum NotesMsg {
    Add(String),
    /// Reload the notes from the gadget.
    Changed,
    Tick,
    Listen,
    Spawn,
    Panic,
    Dismiss,
}

impl NotesView {
    fn note(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

impl View for NotesView {
    const NAME: &'static str = "notes";
    const PREFIX: Option<&'static str> = Some("nn ");
    const RECORD_FRECENCY: bool = true;
    type Context = Notes;
    type Msg = NotesMsg;

    fn open(notes: &Notes, request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
        if request.argument.as_deref() == Some("refuse") {
            return Err("cannot open".into());
        }
        let view = NotesView {
            query: request.query.clone(),
            notes: notes.notes.lock().unwrap().clone(),
            ticking: false,
            log: Arc::clone(&notes.log),
        };
        view.note(format!("open:{}", request.query));
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, notes: &Notes, event: Event<NotesMsg>) -> Cmd<NotesMsg> {
        let held = notes.held.lock().unwrap().take();
        if let Some((entered, released)) = held {
            entered.send(()).expect("the test waits for the entry");
            released.recv().expect("the test releases the update");
        }
        self.note(format!("update:{event:?}"));
        match event {
            Event::Query(query) => self.query = query,
            Event::Msg(NotesMsg::Add(note)) => self.notes.push(note),
            Event::Msg(NotesMsg::Changed) => self.notes = notes.notes.lock().unwrap().clone(),
            Event::Msg(NotesMsg::Listen) => self.ticking = true,
            Event::Msg(NotesMsg::Spawn) => return Cmd::task("mine", async { NotesMsg::Tick }),
            Event::Msg(NotesMsg::Panic) => panic!("the notes view panics on purpose"),
            Event::Msg(NotesMsg::Dismiss) => return Cmd::dismiss(),
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Node<NotesMsg> {
        self.note("view".into());
        let shown: Vec<&String> = self
            .notes
            .iter()
            .filter(|note| note.contains(&self.query))
            .collect();
        ui::list("Notes")
            .items(
                &shown,
                |note| note.as_str(),
                |note| {
                    ui::item(note.as_str(), note.as_str())
                        .primary("Add", NotesMsg::Add((*note).clone()))
                },
            )
            .empty(ui::empty("No notes"))
            .into()
    }

    fn subscriptions(&self) -> Sub<NotesMsg> {
        if self.ticking {
            Sub::batch([
                Sub::every("tick", Duration::from_millis(250), NotesMsg::Tick),
                Sub::selection(),
                Sub::setting("theme"),
            ])
        } else {
            Sub::none()
        }
    }

    fn close(self, _notes: &Notes) {
        self.note("close".into());
        if self.query == "panic-close" {
            panic!("the notes view panics in its close on purpose");
        }
    }
}

pub(crate) fn request(view: &str, query: &str) -> OpenView {
    OpenView {
        view: view.into(),
        argument: None,
        query: query.into(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

/// The host state of a call after a refused tree.
pub(crate) fn resend() -> HostView {
    HostView {
        resend: true,
        ..HostView::default()
    }
}

pub(crate) fn action(message: &NotesMsg) -> UiEvent {
    UiEvent::Action(serde_json::to_string(message).expect("encodes"))
}

fn host() -> (ViewHost<NotesView>, Arc<Notes>) {
    let notes = Notes::with(&["milk", "bread"]);
    (ViewHost::new(Arc::clone(&notes)), notes)
}

fn keys(tree: &WireTree) -> Vec<String> {
    tree.nodes
        .iter()
        .filter(|node| node.kind == "ts.item")
        .filter_map(|node| node.key.clone())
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
                UiEvent::Selected(Some("bread".into())),
            ],
            &HostView::default(),
        )
        .expect("updates");

    assert_eq!(
        notes.take_log(),
        [
            "update:Query(\"b\")",
            "update:Msg(Add(\"butter\"))",
            "update:Selected { stop: Some(\"bread\") }",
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
                milliseconds: 250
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

#[test]
fn tasks_of_a_native_view_are_dropped_with_a_warning() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let reply = host
        .update(ONE, &[action(&NotesMsg::Spawn)], &HostView::default())
        .expect("updates");
    assert_eq!(reply.warnings.len(), 1);
    assert!(
        reply.warnings[0].contains("[\"mine\"]"),
        "{}",
        reply.warnings[0]
    );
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

// ----- the window ------------------------------------------------------------

/// A native view of 10 000 letters, for the window the host asks for.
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

    fn view(&self) -> ui::Node<NotesMsg> {
        ui::list("Letters")
            .items(
                &self.letters,
                |letter| letter.as_str(),
                |letter| ui::item(letter.as_str(), letter.as_str()),
            )
            .into()
    }
}

/// The offset of the collection a tree carries.
fn offset(tree: &WireTree) -> i64 {
    tree.nodes[0]
        .props
        .iter()
        .find(|prop| prop.name == "offset")
        .map_or(0, |prop| match prop.value {
            torchsnap_gadget_ui::Value::Int(offset) => offset,
            _ => panic!("an int offset"),
        })
}

fn shown(start: u32, count: u32) -> HostView {
    HostView {
        window: Some(crate::views::CollectionWindow {
            start,
            count,
            selected: None,
            visible: start..start + 8,
        }),
        ..HostView::default()
    }
}

#[test]
fn a_native_view_builds_the_window_the_host_shows_and_keeps_it_on_a_tick() {
    let host: ViewHost<Shelf> = ViewHost::new(Notes::with(&[]));
    host.open(ONE, &request("shelf", "")).expect("opens");
    let scrolled = host.update(ONE, &[], &shown(5_000, 60)).expect("updates");
    let tree = scrolled.tree.expect("the window moved");
    assert_eq!(offset(&tree), 5_000);
    assert_eq!(keys(&tree).len(), 60);

    let ticked = host
        .update(ONE, &[UiEvent::Tick("t".into())], &shown(5_000, 60))
        .expect("updates");
    assert!(ticked.tree.is_none(), "the same window, the same tree");
}

#[test]
fn a_native_view_opens_around_the_remembered_key() {
    let host: ViewHost<Shelf> = ViewHost::new(Notes::with(&[]));
    let mut open = request("shelf", "");
    open.remembered = Some("l7000".into());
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
        fn view(&self) -> ui::Node<NotesMsg> {
            ui::vstack()
                .child(ui::image(
                    ui::ImageRef::bytes("shot", vec![1u8, 2, 3]),
                    ui::Alt::text("A shot"),
                ))
                .child(ui::image(
                    ui::ImageRef::asset("a.png"),
                    ui::Alt::decorative(),
                ))
                .into()
        }
    }
    let host: ViewHost<Shot> = ViewHost::new(Notes::with(&[]));
    let opened = host.open(ONE, &request("shot", "")).expect("opens");
    let images: Vec<(&str, &[u8])> = opened
        .images
        .iter()
        .map(|(key, bytes)| (key.as_str(), &**bytes))
        .collect();
    assert_eq!(images, [("shot", &[1u8, 2, 3][..])]);
}

thread_local! {
    /// How many items `Picker` built on this test's thread.
    static PICKER_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `Shelf` with the host's matcher, counting the items it builds. A rested
/// selection appends `zz` to every title and keeps the keys.
struct Picker {
    letters: Vec<String>,
    suffix: &'static str,
}

impl View for Picker {
    const NAME: &'static str = "picker";
    type Context = Notes;
    type Msg = NotesMsg;

    fn open(_notes: &Notes, _request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
        Ok((
            Picker {
                letters: (0..10_000).map(|n| format!("l{n}")).collect(),
                suffix: "",
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _notes: &Notes, event: Event<NotesMsg>) -> Cmd<NotesMsg> {
        if let Event::Selected { .. } = event {
            self.suffix = " zz";
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Node<NotesMsg> {
        ui::list("Letters")
            .filter_matcher()
            .items(
                &self.letters,
                |letter| letter.as_str(),
                |letter| {
                    PICKER_BUILT.with(|built| built.set(built.get() + 1));
                    ui::item(letter.as_str(), format!("{letter}{}", self.suffix))
                },
            )
            .into()
    }
}

#[test]
fn a_native_view_s_window_moves_under_one_query_build_only_the_window() {
    let built = || PICKER_BUILT.with(|built| built.replace(0));
    let host: ViewHost<Picker> = ViewHost::new(Notes::with(&[]));
    host.open(ONE, &request("picker", "")).expect("opens");
    built();
    host.update(ONE, &[UiEvent::Query("l1".into())], &shown(0, 50))
        .expect("updates");
    assert_eq!(built(), 10_000, "the query matches every letter once");

    let moved = host.update(ONE, &[], &shown(200, 50)).expect("updates");
    assert!(built() <= 50, "the move builds its window only");
    let tree = moved.tree.expect("the window moved");
    assert_eq!(offset(&tree), 200);
}

#[test]
fn a_native_view_s_changed_titles_are_matched_again_under_the_same_query() {
    let host: ViewHost<Picker> = ViewHost::new(Notes::with(&[]));
    host.open(ONE, &request("picker", "")).expect("opens");
    host.update(ONE, &[UiEvent::Query("zz".into())], &shown(0, 50))
        .expect("updates");
    let renamed = host
        .update(ONE, &[UiEvent::Selected(None)], &shown(0, 50))
        .expect("updates");
    let tree = renamed.tree.expect("the titles changed");
    assert_eq!(keys(&tree).len(), 50, "every renamed letter matches");
}
