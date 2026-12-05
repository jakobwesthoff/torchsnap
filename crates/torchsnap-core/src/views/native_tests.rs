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
        host.update(SessionId(3), &[], false).is_err(),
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
            false,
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
        .update(ONE, &[action(&NotesMsg::Listen)], false)
        .expect("updates");
    assert!(same.tree.is_none());
    let again = host.update(ONE, &[], true).expect("updates");
    assert!(again.tree.is_some(), "resend");
}

#[test]
fn the_subscriptions_leave_the_view_with_their_keys() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let reply = host
        .update(ONE, &[action(&NotesMsg::Listen)], false)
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
    host.update(ONE, &[UiEvent::Tick("tick".into())], false)
        .expect("updates");
    host.update(ONE, &[action(&NotesMsg::Listen)], false)
        .expect("updates");
    let log = notes.take_log();
    assert!(
        !log.contains(&"update:Msg(Tick)".to_owned()),
        "a tick before the subscription is dropped: {log:?}"
    );

    host.update(ONE, &[UiEvent::Tick("tick".into())], false)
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
            false,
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
            false,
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
        .update(ONE, &[envelope("other"), envelope("notes")], false)
        .expect("updates");
    assert_eq!(notes.take_log(), ["update:Msg(Changed)", "view"]);
    assert!(reply.warnings.is_empty(), "{:?}", reply.warnings);
}

#[test]
fn tasks_of_a_native_view_are_dropped_with_a_warning() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let reply = host
        .update(ONE, &[action(&NotesMsg::Spawn)], false)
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
        .update(ONE, &[action(&NotesMsg::Dismiss)], false)
        .expect("updates");
    assert_eq!(reply.effects, [Effect::Dismiss]);
}

#[test]
fn a_panic_in_update_leaves_no_session_behind() {
    let (host, _) = host();
    host.open(ONE, &request("notes", "")).expect("opens");
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        host.update(ONE, &[action(&NotesMsg::Panic)], false)
    }));
    assert!(panicked.is_err());
    assert_eq!(
        host.update(ONE, &[], false).err().as_deref(),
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
    assert!(host.update(ONE, &[], false).is_err());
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
