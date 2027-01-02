// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ui` export of a gadget with views, driven the way the host
//! drives it: `describe`, then `open`, `update` and `close` per session.

use std::cell::RefCell;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, Sub, View, ViewInfo, ui};

use super::update as update_session;
use super::*;
use crate::testing::{self, Fakes};
use crate::torchsnap::gadget::ui_types::{
    Effect as WitEffect, Event as WitEvent, HostState, OpenRequest as WitOpenRequest,
    SettingChange, Subscription, Surface as WitSurface,
};
use crate::{Gadget, GadgetEvent, GadgetViews, StartContext, UiGuest, time};

/// How many sessions are open on this thread.
fn open_sessions() -> usize {
    SESSIONS.with(|sessions| sessions.borrow().len())
}

#[test]
fn the_last_select_sets_the_selected_key_beside_an_extension() {
    use torchsnap_gadget_ui::Effect;
    let unknown = Effect::Extension {
        kind: "later".into(),
        args: Vec::new(),
    };
    let effects = vec![
        Effect::Select("first".into()),
        Effect::Select("last".into()),
        unknown,
    ];
    assert_eq!(selected_by(&effects), Some("last".into()));
    assert_eq!(selected_by(&[]), None);
}

thread_local! {
    /// What the views and the gadget did, in order.
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn note(line: impl Into<String>) {
    LOG.with(|log| log.borrow_mut().push(line.into()));
}

fn log() -> Vec<String> {
    LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

struct Notes {
    notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum NotesMsg {
    Add(String),
    /// Starts a task that sleeps, so a test sees when it is polled.
    Wait,
    Waited,
}

impl Gadget for Notes {
    type Msg = NotesMsg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<NotesMsg>), String> {
        Ok((
            Notes {
                notes: vec!["milk".into(), "bread".into()],
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, event: GadgetEvent<NotesMsg>) -> Cmd<NotesMsg> {
        let GadgetEvent::Msg(message) = event else {
            return Cmd::none();
        };
        note(format!("gadget:{message:?}"));
        match message {
            NotesMsg::Add(text) => {
                self.notes.push(text);
                Cmd::fail("added")
            }
            NotesMsg::Wait => Cmd::task("wait", async {
                let _ = time::sleep(Duration::from_secs(1)).await;
                NotesMsg::Waited
            }),
            NotesMsg::Waited => Cmd::none(),
        }
    }
}

struct ListView {
    query: String,
    notes: Vec<String>,
    listening: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ListMsg {
    Add(String),
    Wait,
    Spawn,
    Listen,
    Tick,
    Close,
    Show(String),
    /// Starts a `Cmd::run` under the key that succeeds.
    RunOk(String),
    /// Starts a `Cmd::run` under the key that fails.
    RunFails(String),
    /// Starts a `Cmd::run` under the key that sleeps and then fails.
    RunWaits(String),
    Stop(String),
}

impl View for ListView {
    const NAME: &'static str = "list";
    const TITLE: Option<&'static str> = Some("Notes");
    const PREFIX: Option<&'static str> = Some("n ");
    const RECORD_FRECENCY: bool = true;
    type Context = Notes;
    type Msg = ListMsg;

    fn open(notes: &Notes, request: OpenRequest) -> Result<(Self, Cmd<ListMsg>), String> {
        if request.argument.as_deref() == Some("refuse") {
            return Err("cannot open".into());
        }
        note(format!("open:{}", request.query));
        if request.surface == torchsnap_gadget_ui::Surface::Settings {
            note("surface:settings");
        }
        Ok((
            ListView {
                query: request.query,
                notes: notes.notes.clone(),
                listening: false,
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, notes: &Notes, event: Event<ListMsg>) -> Cmd<ListMsg> {
        note(format!("update:{event:?}"));
        match event {
            Event::Query(query) => {
                self.query = query;
                Cmd::none()
            }
            Event::Msg(ListMsg::Add(text)) => {
                self.notes.push(text.clone());
                Cmd::batch([
                    Cmd::fail("view first"),
                    crate::to_gadget::<Notes, ListMsg>(NotesMsg::Add(text)),
                ])
            }
            Event::Msg(ListMsg::Wait) => crate::to_gadget::<Notes, ListMsg>(NotesMsg::Wait),
            Event::Msg(ListMsg::Spawn) => Cmd::task("mine", async { ListMsg::Tick }),
            Event::Msg(ListMsg::Listen) => {
                self.listening = true;
                Cmd::none()
            }
            Event::Msg(ListMsg::Close) => Cmd::close_view(),
            Event::Msg(ListMsg::Show(text)) => Cmd::fail(text),
            Event::Msg(ListMsg::RunOk(key)) => Cmd::run(key, async { Ok(()) }),
            Event::Msg(ListMsg::RunFails(key)) => {
                Cmd::run(key, async { Err("the work failed".into()) })
            }
            Event::Msg(ListMsg::RunWaits(key)) => Cmd::run(key, async {
                let _ = time::sleep(Duration::from_secs(1)).await;
                Err("too late".into())
            }),
            Event::Msg(ListMsg::Stop(key)) => Cmd::cancel(key),
            Event::SettingChanged { .. } | Event::Selected { .. } => {
                self.notes = notes.notes.clone();
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<ListMsg> {
        note("view");
        let rows: Vec<_> = self
            .notes
            .iter()
            .filter(|note| note.contains(&self.query))
            .map(|text| {
                ui::list_entry(ui::ListEntry {
                    actions: ui::Actions::new().primary("Close", ListMsg::Close),
                    ..ui::ListEntry::new(text.as_str(), ui::Line::sanitized(text))
                })
            })
            .collect();
        ui::list(ui::List::new("notes", ui::Line::sanitized("Notes"), rows))
    }

    fn subscriptions(&self) -> Vec<Sub<ListMsg>> {
        if self.listening {
            vec![
                Sub::every("clock", Duration::from_secs(1), ListMsg::Tick),
                Sub::selection(),
                Sub::setting("units"),
                // A repeated key: the host runs the first timer of a key,
                // and a tick of it delivers the first one's message.
                Sub::every("clock", Duration::from_secs(2), ListMsg::Listen),
            ]
        } else {
            Vec::new()
        }
    }
}

struct OtherView;

impl View for OtherView {
    const NAME: &'static str = "other";
    type Context = Notes;
    type Msg = ListMsg;

    fn open(_: &Notes, _: OpenRequest) -> Result<(Self, Cmd<ListMsg>), String> {
        Ok((OtherView, Cmd::none()))
    }

    fn update(&mut self, _: &Notes, event: Event<ListMsg>) -> Cmd<ListMsg> {
        note(format!("other:{event:?}"));
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<ListMsg> {
        ui::status_line(ui::Line::sanitized("other"))
    }

    fn close(self, _: &Notes) {
        note("other:closed");
    }
}

crate::wire_gadget!(NotesWiring for Notes, views: [ListView, OtherView]);

fn started() {
    testing::fakes();
    crate::runtime::start::<Notes>().expect("starts");
    log();
}

fn request(view: &str, query: &str) -> WitOpenRequest {
    WitOpenRequest {
        view: view.into(),
        surface: WitSurface::Launcher,
        argument: None,
        query: query.into(),
        collections: Vec::new(),
    }
}

fn state() -> HostState {
    HostState {
        resend: false,
        collections: Vec::new(),
        images_missing: Vec::new(),
    }
}

fn action(message: &ListMsg) -> WitEvent {
    WitEvent::Action(crate::data::encode(message).expect("encodes"))
}

fn update(id: u64, events: Vec<WitEvent>) -> crate::torchsnap::gadget::ui_types::ViewUpdate {
    <NotesWiring as UiGuest>::update(id, events, state()).expect("the session is open")
}

#[test]
fn define_gadget_emits_gadget_views_with_each_view_info() {
    assert_eq!(
        <Notes as GadgetViews>::views(),
        [
            ViewInfo::new("list", Some("n ".into()), true).with_title(Some("Notes".into())),
            ViewInfo::new("other", None, false)
        ]
    );
    let described = <NotesWiring as UiGuest>::describe();
    let names: Vec<_> = described
        .iter()
        .map(|info| {
            (
                info.name.as_str(),
                info.title.as_deref(),
                info.prefix.as_deref(),
                info.record_frecency,
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("list", Some("Notes"), Some("n "), true),
            ("other", None, None, false)
        ]
    );
}

#[test]
fn open_routes_by_the_view_name_and_refuses_an_unknown_one() {
    started();
    let opened = <NotesWiring as UiGuest>::open(1, request("list", "mi")).expect("opens");
    let tree = opened.render.expect("the first tree");
    let tree = <ui::Primitive<String> as testing::FromWire>::from_wire(
        &torchsnap_gadget_ui::wire::TreeJson::from_json(tree),
        testing::Root::View,
        &testing::Caps::HOST,
    )
    .expect("the host takes the tree");
    let keys: Vec<&str> = testing::index::index(&tree)
        .actionables
        .iter()
        .map(|actionable| actionable.key)
        .collect();
    assert_eq!(keys, ["milk"]);
    assert_eq!(log(), ["open:mi", "view"]);

    let unknown = <NotesWiring as UiGuest>::open(2, request("nope", ""));
    assert_eq!(
        unknown.err().as_deref(),
        Some("the gadget has no view \"nope\"")
    );

    let mut refused = request("list", "");
    refused.argument = Some("refuse".into());
    let refused = <NotesWiring as UiGuest>::open(3, refused);
    assert_eq!(refused.err().as_deref(), Some("cannot open"));
    assert_eq!(session_view(3), None, "a refused open leaves no session");
}

#[test]
fn update_runs_once_per_event_in_order_then_view_once() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    log();
    update(
        1,
        vec![
            WitEvent::QueryChanged("b".into()),
            action(&ListMsg::Listen),
            WitEvent::SelectionChanged(Some(crate::torchsnap::gadget::ui_types::Selection {
                stop_key_path: "notes".into(),
                key: "bread".into(),
            })),
            WitEvent::SelectionChanged(None),
        ],
    );
    assert_eq!(
        log(),
        [
            "update:Query(\"b\")",
            "update:Msg(Listen)",
            "update:Selected { stop_key_path: Some(\"notes\"), key: Some(\"bread\") }",
            "update:Selected { stop_key_path: None, key: None }",
            "view"
        ]
    );
}

#[test]
fn an_unchanged_tree_is_sent_as_none_and_resend_sends_it_again() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    assert!(update(1, vec![action(&ListMsg::Listen)]).render.is_none());
    assert!(
        update(1, vec![WitEvent::QueryChanged("b".into())])
            .render
            .is_some()
    );

    let resent = <NotesWiring as UiGuest>::update(
        1,
        Vec::new(),
        HostState {
            resend: true,
            ..state()
        },
    )
    .expect("open");
    assert!(resent.render.is_some(), "the host refused the last tree");
}

#[test]
fn a_task_from_a_view_runs_in_the_session_that_started_it() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    let answer = update_session::<Notes, ListView>(1, vec![action(&ListMsg::Spawn)], &state())
        .expect("open");
    assert!(answer.wake.is_empty(), "the task finished in the call");
    assert!(
        log().contains(&"update:Msg(Tick)".to_owned()),
        "its message reached the view"
    );
}

#[test]
fn starting_again_forgets_the_sessions_of_the_old_gadget() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    assert_eq!(open_sessions(), 1);

    crate::runtime::start::<Notes>().expect("starts again");

    assert_eq!(open_sessions(), 0);
}

#[test]
fn to_gadget_runs_the_gadget_update_after_the_view_in_the_same_call() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    log();
    let answer = update(1, vec![action(&ListMsg::Add("eggs".into()))]);
    assert_eq!(
        log(),
        ["update:Msg(Add(\"eggs\"))", "gadget:Add(\"eggs\")", "view"]
    );
    let messages: Vec<_> = answer
        .effects
        .iter()
        .map(|effect| match effect {
            WitEffect::Fail(text) => text.as_str(),
            other => panic!("only messages, got {other:?}"),
        })
        .collect();
    assert_eq!(messages, ["view first", "added"]);
    let notes =
        crate::runtime::with_gadget::<Notes, _>(|notes| notes.notes.clone()).expect("started");
    assert_eq!(notes, ["milk", "bread", "eggs"]);
}

#[test]
fn to_gadget_sets_wake_gadget_so_the_gadget_scope_reports_its_subscriptions() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    assert!(!update(1, vec![WitEvent::QueryChanged("x".into())]).wake_gadget);
    assert!(update(1, vec![action(&ListMsg::Add("eggs".into()))]).wake_gadget);
}

#[test]
fn to_gadget_tasks_are_not_polled_in_the_ui_call() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    let answer = update(1, vec![action(&ListMsg::Wait)]);
    assert!(answer.wake_gadget);
    assert!(testing::pending().is_empty(), "the task has not run yet");

    // The gadget-scope call the host makes for `wake-gadget` polls it.
    crate::adapter::gadget_events_update::<Notes>(crate::test_support::wire_update(Vec::new()))
        .expect("runs");
    assert_eq!(testing::pending().len(), 1);
}

#[test]
fn notify_reaches_only_sessions_of_its_view() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    <NotesWiring as UiGuest>::open(2, request("other", "")).expect("opens");
    log();

    crate::notify::<ListView>(&ListMsg::Listen);
    let [(None, envelope)] = &Fakes::current().notified()[..] else {
        panic!("one notify for every session");
    };
    // The host hands the message to every open session of the gadget.
    Fakes::current().take_logs();
    update(1, vec![WitEvent::Message(envelope.clone())]);
    update(2, vec![WitEvent::Message(envelope.clone())]);
    assert_eq!(log(), ["update:Msg(Listen)", "view"]);
    // The session of the other view drops it silently, as such a message
    // reaches it with every notify.
    assert!(Fakes::current().take_logs().is_empty());
}

#[test]
fn selection_and_setting_subscriptions_leave_the_view_in_list_order() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    let answer = update(1, vec![action(&ListMsg::Listen)]);
    let kinds: Vec<String> = answer
        .subscriptions
        .iter()
        .map(|subscription| match subscription {
            Subscription::Every(timer) => format!("every:{}:{}", timer.key, timer.interval_ms),
            Subscription::Selection => "selection".to_owned(),
            Subscription::Setting(key) => format!("setting:{key}"),
            Subscription::Extension(extension) => format!("extension:{}", extension.kind),
            Subscription::Clipboard => "clipboard".to_owned(),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "every:clock:1000",
            "selection",
            "setting:units",
            "every:clock:2000"
        ],
        "the list crosses as the view returned it, a repeated key included"
    );

    // A tick reaches the view as the message of the first timer of its key.
    log();
    update(1, vec![WitEvent::Tick("clock".into())]);
    assert_eq!(log(), ["update:Msg(Tick)", "view"]);
    update(1, vec![WitEvent::Tick("gone".into())]);
    assert_eq!(
        log(),
        ["view"],
        "a timer that left the list delivers nothing"
    );
}

#[test]
fn the_session_map_is_empty_after_close() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    <NotesWiring as UiGuest>::open(2, request("other", "")).expect("opens");
    assert_eq!(open_sessions(), 2);
    <NotesWiring as UiGuest>::close(2);
    assert_eq!(log().last().map(String::as_str), Some("other:closed"));
    <NotesWiring as UiGuest>::close(1);
    assert_eq!(open_sessions(), 0);
    // The host closes a session whose open it never saw finish too.
    <NotesWiring as UiGuest>::close(7);
    assert_eq!(open_sessions(), 0);
    let gone = <NotesWiring as UiGuest>::update(1, Vec::new(), state());
    assert_eq!(gone.err().as_deref(), Some("no session 1 is open"));
}

#[test]
fn stopping_the_gadget_forgets_its_sessions() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    crate::runtime::stop();
    assert_eq!(open_sessions(), 0);
}

#[test]
fn an_undecodable_action_or_notify_is_dropped_with_a_warning() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    log();
    update(
        1,
        vec![
            WitEvent::Action("not json".into()),
            WitEvent::Message("{}".into()),
        ],
    );
    assert_eq!(log(), ["view"]);
    let warnings = Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| record.message.starts_with("Dropped"))
        .count();
    assert_eq!(warnings, 2);
}

#[test]
fn a_completed_event_is_not_an_author_event() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    log();
    Fakes::current().take_logs();

    // No request of the session waits on this id.
    update(
        1,
        vec![WitEvent::Completed(7), WitEvent::QueryChanged("b".into())],
    );

    assert_eq!(log(), ["update:Query(\"b\")", "view"]);
    assert!(
        Fakes::current().take_logs().is_empty(),
        "a completion is no event to warn about"
    );
}

#[test]
fn a_second_open_of_one_session_is_refused() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    let again = <NotesWiring as UiGuest>::open(1, request("other", ""));
    assert_eq!(
        again.err().as_deref(),
        Some("the session 1 is open already")
    );
    assert_eq!(session_view(1), Some("list"));
}

#[test]
fn a_view_opened_for_the_settings_page_hears_its_surface() {
    started();
    let settings = WitOpenRequest {
        surface: WitSurface::Settings,
        ..request("list", "")
    };
    open_export::<Notes, ListView>(1, settings).expect("opens");
    assert!(log().contains(&"surface:settings".to_owned()));
    open_export::<Notes, ListView>(2, request("list", "")).expect("opens");
    assert!(
        !log().contains(&"surface:settings".to_owned()),
        "the launcher's open does not say settings"
    );
}

#[test]
fn a_setting_change_reaches_the_view_with_its_json_value() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    log();
    Fakes::current().take_logs();
    let change = |value: &str| {
        WitEvent::SettingChanged(SettingChange {
            key: "theme".into(),
            value: value.into(),
        })
    };

    update(1, vec![change("\"dark\""), change("not json")]);

    assert_eq!(
        log(),
        [
            "update:SettingChanged { key: \"theme\", value: String(\"dark\") }",
            "view"
        ]
    );
    let warnings: Vec<_> = Fakes::current()
        .take_logs()
        .into_iter()
        .map(|record| record.message)
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("Dropped the change of setting `theme` for the view list:"),
        "{}",
        warnings[0]
    );
}

#[test]
fn the_effects_of_several_events_come_back_in_their_order() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");

    let answer = update(
        1,
        vec![
            action(&ListMsg::Show("one".into())),
            action(&ListMsg::Close),
            action(&ListMsg::Show("two".into())),
        ],
    );

    let effects: Vec<&str> = answer
        .effects
        .iter()
        .map(|effect| match effect {
            WitEffect::Fail(text) => text.as_str(),
            WitEffect::CloseView => "close-view",
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(effects, ["one", "close-view", "two"]);
}

#[test]
fn a_failing_run_task_is_warned_of_and_one_that_succeeds_or_is_cancelled_is_not() {
    started();
    <NotesWiring as UiGuest>::open(1, request("list", "")).expect("opens");
    Fakes::current().take_logs();

    update(1, vec![action(&ListMsg::RunOk("fine".into()))]);
    update(1, vec![action(&ListMsg::RunWaits("gone".into()))]);
    let sleeps = Fakes::current().started_requests();
    let [(sleep, _)] = sleeps.as_slice() else {
        panic!("one sleep, got {}", sleeps.len());
    };
    update(1, vec![action(&ListMsg::Stop("gone".into()))]);
    Fakes::current().finish_sleep(*sleep);
    update(1, vec![WitEvent::Completed(*sleep)]);
    assert!(Fakes::current().take_logs().is_empty());

    update(1, vec![action(&ListMsg::RunFails("sync".into()))]);

    let records = Fakes::current().take_logs();
    let warnings: Vec<&str> = records
        .iter()
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        ["Could not finish the task `sync`: the work failed"]
    );
    assert_eq!(records[0].level, crate::logging::Level::Warn);
}

/// Notes its drop, so a test sees when the task that holds it went.
struct NotesItsDrop;

impl Drop for NotesItsDrop {
    fn drop(&mut self) {
        note("task dropped");
    }
}

/// A view whose open starts a task that waits.
struct HoldingView;

impl View for HoldingView {
    const NAME: &'static str = "holding";
    type Context = Notes;
    type Msg = ListMsg;

    fn open(_: &Notes, _: OpenRequest) -> Result<(Self, Cmd<ListMsg>), String> {
        let held = NotesItsDrop;
        let wait = Cmd::task("held", async move {
            let _held = held;
            let _ = time::sleep(Duration::from_secs(1)).await;
            ListMsg::Tick
        });
        Ok((HoldingView, wait))
    }

    fn update(&mut self, _: &Notes, _: Event<ListMsg>) -> Cmd<ListMsg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<ListMsg> {
        ui::status_line(ui::Line::sanitized("holding"))
    }

    fn close(self, _: &Notes) {
        note("holding:closed");
    }
}

#[test]
fn closing_a_view_drops_its_tasks_before_the_views_close() {
    started();
    open_export::<Notes, HoldingView>(1, request("holding", "")).expect("opens");
    log();

    super::close::<Notes, HoldingView>(1);

    assert_eq!(log(), ["task dropped", "holding:closed"]);
}

/// A shot by key twice, one key without bytes, and a file of the package.
struct PicturedView;

impl View for PicturedView {
    const NAME: &'static str = "pictured";
    type Context = Notes;
    type Msg = ListMsg;

    fn open(_: &Notes, _: OpenRequest) -> Result<(Self, Cmd<ListMsg>), String> {
        Ok((PicturedView, Cmd::none()))
    }

    fn update(&mut self, _: &Notes, _: Event<ListMsg>) -> Cmd<ListMsg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<ListMsg> {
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

    fn image(&self, key: &str) -> Option<std::sync::Arc<[u8]>> {
        (key == "shot").then(|| std::sync::Arc::from(vec![1u8, 2, 3]))
    }
}

#[test]
fn a_picture_named_twice_is_sent_once_and_a_key_without_bytes_is_warned_of_once() {
    started();
    Fakes::current().take_logs();

    let first = open_export::<Notes, PicturedView>(1, request("pictured", "")).expect("opens");
    let resent = update_session::<Notes, PicturedView>(
        1,
        Vec::new(),
        &HostState {
            resend: true,
            ..state()
        },
    )
    .expect("open");

    let images: Vec<(&str, &[u8])> = first
        .images
        .iter()
        .map(|image| (image.key.as_str(), image.bytes.as_slice()))
        .collect();
    assert_eq!(images, [("shot", &[1u8, 2, 3][..])]);
    assert_eq!(resent.images.len(), 1, "a resend brings it once again");
    let warnings: Vec<_> = Fakes::current()
        .take_logs()
        .into_iter()
        .map(|record| record.message)
        .collect();
    assert_eq!(
        warnings,
        [
            "Showed the placeholder for the image \"gone\" of the view pictured: the view gives no bytes for it"
        ]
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

/// A view whose tree holds such a message.
struct StubbornView;

impl View for StubbornView {
    const NAME: &'static str = "stubborn";
    type Context = Notes;
    type Msg = Unencodable;

    fn open(_: &Notes, _: OpenRequest) -> Result<(Self, Cmd<Unencodable>), String> {
        Ok((StubbornView, Cmd::none()))
    }

    fn update(&mut self, _: &Notes, _: Event<Unencodable>) -> Cmd<Unencodable> {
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
fn a_tree_whose_message_does_not_encode_is_not_sent_and_each_call_says_why() {
    started();
    Fakes::current().take_logs();
    let warnings = || -> Vec<String> {
        Fakes::current()
            .take_logs()
            .into_iter()
            .map(|record| record.message)
            .collect()
    };
    let says_why = |warnings: &[String]| {
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].starts_with("Could not send the tree of the view stubborn: ")
                && warnings[0].contains("this message does not encode"),
            "{}",
            warnings[0]
        );
    };

    let opened = open_export::<Notes, StubbornView>(1, request("stubborn", ""))
        .expect("the open itself works");

    assert!(opened.render.is_none(), "no tree goes out");
    assert!(opened.images.is_empty());
    says_why(&warnings());

    let again = update_session::<Notes, StubbornView>(1, Vec::new(), &state()).expect("open");
    assert!(again.tree.is_none());
    says_why(&warnings());
}
