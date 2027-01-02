// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::without_views;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, QueryResponse, ui};
use torchsnap_ui_kit::Action;

use super::*;
use crate::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::testing::{self, Fakes};
use crate::wit_ui_types::Effect as WitEffect;
use crate::{
    Gadget, GadgetEvent, GadgetEventsGuest, LifecycleGuest, QueryGuest, StartContext, StatsReply,
    UiGuest, adapter,
};

thread_local! {
    static STOPS: Cell<u32> = const { Cell::new(0) };
    static STARTS: Cell<u32> = const { Cell::new(0) };
}

/// How many `Counter` values were built on this thread.
fn starts() -> u32 {
    STARTS.with(Cell::get)
}

fn stops() -> u32 {
    STOPS.with(Cell::get)
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn warnings() -> Vec<String> {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, crate::logging::Level::Warn))
        .map(|record| record.message)
        .collect()
}

// =========================================================
// Test gadgets
// =========================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Bump,
    Dismiss,
    Show(String),
    Both,
    Reenter,
    ReenterStart,
    ReenterStop,
}

/// Records every event it sees, so a test can read what reached it.
struct Counter {
    count: u32,
    seen: Vec<String>,
}

impl Gadget for Counter {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        STARTS.with(|starts| starts.set(starts.get() + 1));
        Ok((
            Counter {
                count: 0,
                seen: Vec::new(),
            },
            Cmd::none(),
        ))
    }

    fn stop(self) {
        STOPS.with(|stops| stops.set(stops.get() + 1));
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::ClipboardChanged => Cmd::none(),
            GadgetEvent::Msg(Msg::Bump) => {
                self.count += 1;
                self.seen.push("msg:Bump".into());
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Dismiss) => Cmd::dismiss(),
            GadgetEvent::Msg(Msg::Show(text)) => Cmd::show_message(text),
            GadgetEvent::Msg(Msg::Both) => Cmd::batch([Cmd::dismiss(), Cmd::show_message("both")]),
            GadgetEvent::Msg(Msg::Reenter) => {
                let inner = query::<Counter>(&QueryRequest::new("x"));
                self.seen.push(format!("reenter:{:?}", inner.err()));
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::ReenterStart) => {
                let inner = start::<Counter>();
                self.seen.push(format!("reenter-start:{inner:?}"));
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::ReenterStop) => {
                stop();
                self.seen.push("reenter-stop".into());
                Cmd::none()
            }
            GadgetEvent::Shortcut(id) => {
                self.seen.push(format!("shortcut:{id}"));
                match id.as_str() {
                    "dismiss" => Cmd::dismiss(),
                    "open-settings" => Cmd::open_settings(),
                    "fail" => Cmd::show_message("no network"),
                    "both" => Cmd::batch([Cmd::open_settings(), Cmd::show_message("both")]),
                    _ => Cmd::none(),
                }
            }
            GadgetEvent::SettingChanged { key, value } => {
                self.seen.push(format!("setting:{key}={value}"));
                match key.as_str() {
                    "dismiss" => Cmd::dismiss(),
                    "fail" => Cmd::show_message("the key is not valid"),
                    _ => Cmd::none(),
                }
            }
            GadgetEvent::SettingsAction(id) => {
                self.seen.push(format!("settings-action:{id}"));
                match id.as_str() {
                    "settings_fail" => Cmd::show_message("clear failed"),
                    "settings_blank" => Cmd::show_message("  "),
                    "settings_twice" => {
                        Cmd::batch([Cmd::show_message("first"), Cmd::show_message("second")])
                    }
                    "settings_dismiss" => Cmd::dismiss(),
                    "settings_close" => Cmd::close_view(),
                    "settings_open_view" => {
                        Cmd::open_view(torchsnap_gadget_ui::ViewRequest::named("v"))
                    }
                    "settings_open_settings" => Cmd::open_settings(),
                    "settings_set_query" => Cmd::set_query("q"),
                    "settings_select" => Cmd::select("k"),
                    "settings_extension" => Cmd::extension("x", Vec::new()),
                    "settings_both" => Cmd::batch([Cmd::dismiss(), Cmd::show_message("both")]),
                    "settings_message_and_settings" => {
                        Cmd::batch([Cmd::show_message("both"), Cmd::open_settings()])
                    }
                    "settings_reenter" => {
                        let inner = adapter::gadget_events_stats::<Counter>(
                            crate::test_support::wire_stats("settings_counts"),
                        );
                        self.seen.push(format!("reenter:{inner:?}"));
                        Cmd::none()
                    }
                    _ => Cmd::none(),
                }
            }
        }
    }

    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let query = request.query.as_str();
        let prefix = request.matched_prefix.as_deref();
        match query {
            "panic" => panic!("the gadget panics in search"),
            "dismiss" => (QueryResponse::nothing(), Cmd::dismiss()),
            "nothing" => (QueryResponse::nothing(), Cmd::none()),
            _ => {
                let title = format!("count {} prefix {prefix:?}", self.count);
                let row = ui::item("counter", title)
                    .primary("Bump", Msg::Bump)
                    .scored(10);
                (QueryResponse::results(vec![row]), Cmd::none())
            }
        }
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        vec![
            ui::item("counter", "Counter")
                .keywords(["count"])
                .primary("Bump", Msg::Bump),
        ]
    }

    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        match item {
            "counts" | "settings_counts" => {
                Ok(StatsReply::new().row("Count", self.count.to_string()))
            }
            other => Err(format!("no statistics: {other}")),
        }
    }
}

/// Implements only what is required.
struct Quiet;

impl Gadget for Quiet {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Quiet, Cmd::none()))
    }
}

struct FailsToStart;

impl Gadget for FailsToStart {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Err("no token".into())
    }

    fn stop(self) {
        STOPS.with(|stops| stops.set(stops.get() + 100));
    }
}

struct DismissesAtStart;

impl Gadget for DismissesAtStart {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((DismissesAtStart, Cmd::dismiss()))
    }
}

struct Prefixed;

impl Gadget for Prefixed {
    type Msg = Msg;
    const PREFIXES: &'static [&'static str] = &["="];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Prefixed, Cmd::none()))
    }
}

/// `=` as its search prefix and a view under `v `.
struct PrefixedWithView;

impl Gadget for PrefixedWithView {
    type Msg = Msg;
    const PREFIXES: &'static [&'static str] = &["="];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((PrefixedWithView, Cmd::none()))
    }
}

impl crate::GadgetViews for PrefixedWithView {
    fn views() -> Vec<crate::ViewInfo> {
        vec![crate::ViewInfo::new("calc", Some("v ".into()), false)]
    }
}

/// A message that encodes but cannot be decoded again.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Lossy {
    Fine,
    #[serde(skip_deserializing)]
    Lost,
}

struct LossyGadget;

impl Gadget for LossyGadget {
    type Msg = Lossy;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Lossy>), String> {
        Ok((LossyGadget, Cmd::none()))
    }

    fn query(&mut self, _request: &QueryRequest) -> (QueryResponse<Lossy>, Cmd<Lossy>) {
        let rows = vec![
            ui::item("a", "A").primary("Go", Lossy::Fine).scored(1),
            ui::item("b", "B").copy(Action::new(Lossy::Lost)).scored(1),
        ];
        (QueryResponse::results(rows), Cmd::none())
    }
}

/// A catalog entry whose action cannot be decoded again.
struct LossyCatalogGadget;

impl Gadget for LossyCatalogGadget {
    type Msg = Lossy;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Lossy>), String> {
        Ok((LossyCatalogGadget, Cmd::none()))
    }

    fn catalog(&self) -> Vec<ui::Item<Lossy>> {
        vec![ui::item("lost", "Lost").primary("Go", Lossy::Lost)]
    }
}

crate::wire_gadget!(CounterWiring for Counter);

fn seen() -> Vec<String> {
    with_gadget::<Counter, _>(|counter| counter.seen.clone()).expect("a counter is started")
}

fn start_counter() {
    fakes_fresh();
    start::<Counter>().expect("starts");
}

fn fakes_fresh() {
    testing::fakes();
    // A test that panicked earlier on this thread may have left a gadget
    // behind; the cell is per thread and the harness reuses threads.
    stop();
    stop();
    STOPS.with(|stops| stops.set(0));
    STARTS.with(|starts| starts.set(0));
}

fn titles(response: &QueryResponse<Msg>) -> Vec<String> {
    response
        .rows()
        .iter()
        .map(|row| row.item.title_text().to_owned())
        .collect()
}

// =========================================================
// The cell
// =========================================================

#[test]
fn the_value_is_held_between_calls() {
    start_counter();
    for _ in 0..2 {
        dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::Bump)).expect("started");
    }
    let answer = query::<Counter>(&QueryRequest::new("q")).expect("started");
    assert_eq!(titles(&answer.value), ["count 2 prefix None"]);
}

#[test]
fn a_call_from_inside_a_call_finds_the_gadget_busy_and_leaves_it_intact() {
    start_counter();
    dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::Reenter)).expect("started");
    assert_eq!(seen(), ["reenter:Some(Busy)"]);
    let answer = query::<Counter>(&QueryRequest::new("q")).expect("the value is back");
    assert_eq!(titles(&answer.value).len(), 1);
}

#[test]
fn a_start_from_inside_a_call_is_refused_and_builds_no_second_value() {
    start_counter();
    dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::Bump)).expect("started");
    dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::ReenterStart)).expect("started");
    assert_eq!(
        seen(),
        [
            "msg:Bump",
            "reenter-start:Err(\"gadget is busy with another call\")"
        ]
    );
    assert_eq!(
        starts(),
        1,
        "no second value was built to be dropped unseen"
    );
    assert_eq!(stops(), 0);
    assert_eq!(with_gadget::<Counter, _>(|c| c.count), Ok(1));
}

#[test]
fn a_stop_from_inside_a_call_warns_and_leaves_the_gadget_started() {
    start_counter();
    dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::ReenterStop)).expect("started");
    assert_eq!(seen(), ["reenter-stop"]);
    assert_eq!(stops(), 0);
    let warned = warnings();
    assert!(
        warned
            .iter()
            .any(|w| w.contains("stop call did not reach the gadget: gadget is busy")),
        "{warned:?}"
    );
}

#[test]
fn a_panic_in_the_gadget_leaves_its_value_in_place() {
    start_counter();
    dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::Bump)).expect("started");
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        query::<Counter>(&QueryRequest::new("panic"))
    }));
    assert!(outcome.is_err(), "the panic reaches the caller");
    let answer = query::<Counter>(&QueryRequest::new("q")).expect("the value is back");
    assert_eq!(titles(&answer.value), ["count 1 prefix None"]);
}

#[test]
fn a_call_before_start_says_the_gadget_is_not_started() {
    fakes_fresh();
    assert_eq!(
        query::<Counter>(&QueryRequest::new("q")).err(),
        Some(Unavailable::NotStarted)
    );
    assert_eq!(Unavailable::NotStarted.to_string(), "gadget is not started");
}

#[test]
fn a_call_for_another_gadget_type_does_not_reach_the_started_one() {
    start_counter();
    assert!(matches!(
        query::<Quiet>(&QueryRequest::new("q")),
        Err(Unavailable::OtherGadget(name)) if name.ends_with("Counter")
    ));
    assert!(query::<Counter>(&QueryRequest::new("q")).is_ok());
}

#[test]
fn a_failed_start_keeps_the_cell_empty_and_carries_the_text() {
    fakes_fresh();
    assert_eq!(start::<FailsToStart>().err().as_deref(), Some("no token"));
    assert_eq!(
        query::<FailsToStart>(&QueryRequest::new("q")).err(),
        Some(Unavailable::NotStarted)
    );
    stop();
    assert_eq!(stops(), 0, "there was nothing to stop");
}

#[test]
fn stop_runs_the_gadgets_stop_once_and_empties_the_cell() {
    start_counter();
    stop();
    assert_eq!(stops(), 1);
    assert_eq!(
        query::<Counter>(&QueryRequest::new("q")).err(),
        Some(Unavailable::NotStarted)
    );
    stop();
    assert_eq!(stops(), 1, "a second stop finds nothing");
}

/// A task of session 4 that waits on a sleep, which has started by the time
/// this returns. Returns the sleep's request id.
fn session_task_waiting_on_a_sleep() -> u64 {
    use crate::executor::{Owner, run, spawn};
    spawn(Owner::Session(4), "waits".to_owned(), async {
        let _ = crate::time::sleep(std::time::Duration::from_secs(60)).await;
        None
    });
    run(Owner::Session(4), |_| {});
    let started = Fakes::current().started_requests();
    started.last().expect("the task started its sleep").0
}

#[test]
fn stop_drops_the_tasks_of_every_owner() {
    start_counter();
    let id = session_task_waiting_on_a_sleep();

    stop();

    assert_eq!(Fakes::current().cancelled_requests(), [id]);
}

#[test]
fn starting_again_drops_the_tasks_of_every_owner() {
    start_counter();
    let id = session_task_waiting_on_a_sleep();

    start::<Counter>().expect("starts again");

    assert_eq!(Fakes::current().cancelled_requests(), [id]);
}

#[test]
fn starting_a_started_gadget_stops_the_old_one_and_warns() {
    start_counter();
    dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::Bump)).expect("started");
    start::<Counter>().expect("starts again");
    assert_eq!(stops(), 1);
    assert_eq!(seen(), Vec::<String>::new(), "the new value is fresh");
    let warned = warnings();
    assert!(
        warned.iter().any(|w| w.contains("already started")),
        "{warned:?}"
    );
}

#[test]
fn starting_another_gadget_type_stops_the_held_one_by_its_own_stop() {
    start_counter();
    start::<Quiet>().expect("starts");
    assert_eq!(stops(), 1, "Counter::stop ran though Quiet was started");
    let warned = warnings();
    assert!(
        warned.iter().any(|w| w.contains("Counter")),
        "the warn names the type that was stopped: {warned:?}"
    );
    stop();
}

// =========================================================
// Effects at each entry point
// =========================================================

#[test]
fn a_result_action_and_a_shortcut_hand_their_effects_to_the_host() {
    start_counter();
    let result =
        dispatch::<Counter>(Entry::Result, GadgetEvent::Msg(Msg::Dismiss)).expect("started");
    assert_eq!(result.value.effects(), [Effect::Dismiss]);
    assert!(result.dropped.is_empty());

    let shortcut = dispatch::<Counter>(Entry::Shortcut, GadgetEvent::Shortcut("dismiss".into()))
        .expect("started");
    assert_eq!(
        shortcut.value.effects(),
        [Effect::Dismiss],
        "the host decides what a shortcut may ask for"
    );
    assert!(shortcut.dropped.is_empty());
}

#[test]
fn a_setting_change_cannot_ask_the_host_for_anything() {
    start_counter();
    let done = dispatch::<Counter>(
        Entry::Setting,
        GadgetEvent::SettingChanged {
            key: "dismiss".into(),
            value: serde_json::json!(1),
        },
    )
    .expect("started");
    assert!(done.value.effects().is_empty());
    assert_eq!(
        done.dropped,
        [Dropped {
            effect: "dismiss",
            entry: Entry::Setting
        }]
    );
    let warned = warnings();
    assert!(
        warned
            .iter()
            .any(|w| w.contains("dismiss") && w.contains("setting change")),
        "the warn names the effect and the entry point: {warned:?}"
    );
}

#[test]
fn the_warn_of_a_dropped_message_says_what_the_message_said() {
    start_counter();

    dispatch::<Counter>(
        Entry::Setting,
        GadgetEvent::SettingChanged {
            key: "fail".into(),
            value: serde_json::json!(1),
        },
    )
    .expect("started");

    assert_eq!(
        warnings(),
        [
            "Dropped the show-message effect at the setting change entry point: nothing there \
             can act on it. It said: the key is not valid"
        ]
    );
}

#[test]
fn a_search_drops_every_effect_it_asks_for() {
    start_counter();
    let done = query::<Counter>(&QueryRequest::new("dismiss")).expect("started");
    assert!(done.value.is_nothing());
    assert_eq!(
        done.dropped,
        [Dropped {
            effect: "dismiss",
            entry: Entry::Search
        }]
    );
}

#[test]
fn a_start_drops_every_effect_it_asks_for() {
    fakes_fresh();
    let dropped = start::<DismissesAtStart>().expect("starts");
    assert_eq!(
        dropped,
        [Dropped {
            effect: "dismiss",
            entry: Entry::Start
        }]
    );
    stop();
}

#[test]
fn the_host_honours_what_the_table_says_per_entry_point() {
    use torchsnap_gadget_ui::ViewRequest;
    let effects = [
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("v")),
        Effect::OpenSettings,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ];
    let result = [true, false, true, true, true, false, false, false];
    let shortcut = [false, false, true, true, true, false, false, false];
    for (index, effect) in effects.iter().enumerate() {
        assert_eq!(honoured(Entry::Result, effect), result[index], "{effect:?}");
        assert_eq!(
            honoured(Entry::Shortcut, effect),
            shortcut[index],
            "{effect:?}"
        );
        for entry in [Entry::Start, Entry::Search, Entry::Setting] {
            assert!(!honoured(entry, effect), "{entry:?} {effect:?}");
        }
    }
}

// =========================================================
// The adapter: what the host sends and what it gets back
// =========================================================

#[test]
fn each_case_of_an_update_reaches_the_gadget_as_its_event() {
    start_counter();
    adapter::gadget_events_update::<Counter>(crate::test_support::wire_update(vec![
        wit_events::GadgetEvent::Action("\"Bump\"".into()),
        wit_events::GadgetEvent::Shortcut("open-history".into()),
        wit_events::GadgetEvent::SettingChanged(crate::wit_ui_types::SettingChange {
            key: "retention".into(),
            value: "5".into(),
        }),
    ]))
    .expect("handled");
    assert_eq!(
        seen(),
        ["msg:Bump", "shortcut:open-history", "setting:retention=5"]
    );
}

#[test]
fn an_action_that_asks_for_dismiss_answers_the_host_with_that_effect() {
    start_counter();
    let update = adapter::gadget_events_update::<Counter>(crate::test_support::wire_update(vec![
        wit_events::GadgetEvent::Action("\"Dismiss\"".into()),
    ]))
    .expect("handled");
    assert!(matches!(
        update.effects.iter().collect::<Vec<_>>().as_slice(),
        [WitEffect::Dismiss]
    ));
}

#[test]
fn the_calls_of_a_gadget_that_is_not_started_answer_neutrally() {
    fakes_fresh();
    let answer = adapter::query::<Counter>(crate::test_support::wire_request("q", None));
    assert!(answer.results.is_none() && answer.inline.is_none() && !answer.wake_gadget);
    assert!(
        Fakes::current().published_catalogs().is_empty(),
        "a gadget that is not started publishes nothing"
    );
    adapter::disable::<Counter>();
    assert_eq!(stops(), 0);
}

#[test]
fn a_search_answers_rows_with_their_actions_encoded() {
    start_counter();
    let answer = adapter::query::<Counter>(crate::test_support::wire_request("q", Some("=")));
    let tree = answer.results.expect("a rows tree");
    let rows = torchsnap_gadget_ui_host::model::validate_results(
        &crate::tree::from_wit(&tree),
        &torchsnap_gadget_ui_host::model::Caps::HOST,
    )
    .expect("the rows pass the host's validator")
    .into_items();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title(), "count 0 prefix Some(\"=\")");
    let primary = rows[0].actions().primary.as_ref().expect("primary action");
    assert_eq!(primary.command, "\"Bump\"");
}

#[test]
fn enable_and_disable_start_and_stop_the_gadget() {
    fakes_fresh();
    adapter::enable::<Counter>().expect("starts");
    assert!(query::<Counter>(&QueryRequest::new("q")).is_ok());
    adapter::disable::<Counter>();
    assert_eq!(stops(), 1);
    assert_eq!(
        adapter::enable::<FailsToStart>(),
        Err("no token".to_string())
    );
}

#[test]
fn the_catalog_hook_reaches_the_gadget() {
    fakes_fresh();
    adapter::enable::<Counter>().expect("starts");
    let published = Fakes::current().published_catalogs();
    assert_eq!(published.len(), 1, "the start publishes the catalog");
    let written: serde_json::Value =
        serde_json::from_str(published[0].as_str()).expect("the SDK writes JSON");
    assert_eq!(written["items"][0]["item"]["key"], "counter");
}

#[test]
fn a_gadget_that_implements_only_start_answers_with_the_defaults() {
    fakes_fresh();
    start::<Quiet>().expect("starts");
    assert!(
        query::<Quiet>(&QueryRequest::new("q"))
            .expect("started")
            .value
            .is_nothing()
    );
    assert!(stats::<Quiet>(&StatsRequest::new("x")).is_err());
    let done = dispatch::<Quiet>(
        Entry::Setting,
        GadgetEvent::SettingChanged {
            key: "k".into(),
            value: serde_json::json!(true),
        },
    )
    .expect("started");
    assert!(done.value.effects().is_empty() && done.dropped.is_empty());
    assert!(catalog::<Quiet>().expect("started").is_empty());
    stop();
}

#[test]
fn the_wiring_forwards_every_guest_trait_to_the_gadget() {
    start_counter();
    <CounterWiring as LifecycleGuest>::disable();
    assert_eq!(stops(), 1);
    <CounterWiring as LifecycleGuest>::enable().expect("starts");
    <CounterWiring as GadgetEventsGuest>::update(crate::test_support::wire_update(vec![
        wit_events::GadgetEvent::Action("\"Bump\"".into()),
    ]))
    .expect("handled");
    assert!(
        <CounterWiring as QueryGuest>::answer(crate::test_support::wire_request("q", None))
            .results
            .is_some()
    );
    assert_eq!(seen(), ["msg:Bump"]);
}

#[test]
fn define_gadget_without_views_describes_none_and_refuses_open() {
    use crate::wit_ui_types::{HostState, OpenRequest};

    start_counter();
    assert!(<CounterWiring as UiGuest>::describe().is_empty());
    let request = OpenRequest {
        view: "calc".into(),
        surface: crate::wit_ui_types::Surface::Launcher,
        argument: None,
        query: String::new(),
        collections: Vec::new(),
    };
    let opened = <CounterWiring as UiGuest>::open(1, request);
    assert_eq!(opened.err().as_deref(), Some("the gadget has no views"));
    let state = HostState {
        resend: false,
        collections: Vec::new(),
        images_missing: Vec::new(),
    };
    let updated = <CounterWiring as UiGuest>::update(1, Vec::new(), state);
    assert_eq!(updated.err().as_deref(), Some("the gadget has no views"));
    <CounterWiring as UiGuest>::close(1);
    assert!(
        seen().is_empty(),
        "no call reached the gadget: {:?}",
        seen()
    );
}

// =========================================================
// Settings page calls
//
// The host asks for a settings item's rows through `stats` and runs an
// action item as a `SettingsAction` event of `update`.
// =========================================================

/// The label and value of each fact of a stats tree.
fn rows_of(tree: &str) -> Vec<(String, String)> {
    testing::facts_of(&torchsnap_gadget_ui::wire::TreeJson::from_json(tree))
        .expect("the host takes the stats")
}

fn settings_stats(item: &str) -> Result<Vec<(String, String)>, String> {
    adapter::gadget_events_stats::<Counter>(crate::test_support::wire_stats(item))
        .map(|tree| rows_of(&tree))
}

fn settings_action(item: &str) -> wit_events::GadgetUpdate {
    adapter::gadget_events_update::<Counter>(crate::test_support::wire_update(vec![
        wit_events::GadgetEvent::SettingsAction(item.into()),
    ]))
    .expect("the update succeeds")
}

fn shown_messages(update: &wit_events::GadgetUpdate) -> Vec<&str> {
    update
        .effects
        .iter()
        .filter_map(|effect| match effect {
            WitEffect::ShowMessage(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_stats_call_answers_the_rows_of_the_gadget() {
    start_counter();
    let rows = settings_stats("settings_counts").expect("known item");
    assert_eq!(
        rows.iter()
            .map(|(label, value)| (label.as_str(), value.as_str()))
            .collect::<Vec<_>>(),
        [("Count", "0")]
    );
    assert!(seen().is_empty(), "the hook is not asked: {:?}", seen());
}

#[test]
fn a_stats_call_for_an_item_the_gadget_does_not_know_is_its_error() {
    start_counter();
    assert_eq!(
        settings_stats("settings_other").expect_err("unknown item"),
        "no statistics: settings_other"
    );
    fakes_fresh();
    start::<Quiet>().expect("starts");
    assert_eq!(
        adapter::gadget_events_stats::<Quiet>(crate::test_support::wire_stats("settings_nope"))
            .expect_err("no statistics"),
        "gadget has no statistics: settings_nope"
    );
}

#[test]
fn an_action_call_reaches_the_gadget_as_a_settings_action_and_answers_without_effects() {
    start_counter();
    assert!(settings_action("settings_clear").effects.is_empty());
    assert_eq!(seen(), ["settings-action:settings_clear"]);
}

#[test]
fn a_message_of_a_failed_settings_action_is_the_error_the_page_shows() {
    start_counter();
    assert_eq!(
        shown_messages(&settings_action("settings_fail")),
        ["clear failed"]
    );
}

#[test]
fn every_message_of_a_settings_action_reaches_the_host_as_it_is() {
    start_counter();
    assert_eq!(shown_messages(&settings_action("settings_blank")), ["  "]);
    assert_eq!(
        shown_messages(&settings_action("settings_twice")),
        ["first", "second"]
    );
    assert!(
        warnings().is_empty(),
        "the host picks one and records the rest"
    );
}

#[test]
fn a_settings_action_drops_the_effects_the_settings_page_cannot_use() {
    for effect in [
        "dismiss",
        "close",
        "open-view",
        "set-query",
        "select",
        "extension",
    ] {
        start_counter();
        let item = format!("settings_{}", effect.replace('-', "_"));
        assert!(settings_action(&item).effects.is_empty(), "{effect}");
        let warned = warnings();
        assert!(
            warned
                .iter()
                .any(|w| w.contains(effect) && w.contains("settings action")),
            "{effect} is dropped with a warn naming effect and entry: {warned:?}"
        );
    }
}

#[test]
fn a_settings_action_may_open_settings_which_is_where_the_user_already_is() {
    start_counter();
    let update = settings_action("settings_open_settings");
    assert!(matches!(
        update.effects.iter().collect::<Vec<_>>().as_slice(),
        [WitEffect::OpenSettings]
    ));
    assert!(warnings().is_empty());
}

#[test]
fn a_message_beside_another_effect_is_the_error_and_the_effect_is_dropped_with_a_warn() {
    start_counter();
    let update = settings_action("settings_both");
    assert_eq!(shown_messages(&update), ["both"]);
    assert_eq!(update.effects.len(), 1, "{:?}", update.effects);
    let warned = warnings();
    assert!(
        warned.iter().any(|w| w.contains("dismiss")),
        "the dropped effect is named: {warned:?}"
    );
}

#[test]
fn the_host_honours_a_message_and_open_settings_from_a_settings_action() {
    let effects = [
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(torchsnap_gadget_ui::ViewRequest::named("v")),
        Effect::OpenSettings,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ];
    let expected = [false, false, false, true, true, false, false, false];
    for (effect, expected) in effects.iter().zip(expected) {
        assert_eq!(
            honoured(Entry::SettingsAction, effect),
            expected,
            "{effect:?}"
        );
    }
}

#[test]
fn a_settings_call_from_inside_a_call_finds_the_gadget_busy() {
    start_counter();
    settings_action("settings_reenter");
    let inner = seen()
        .into_iter()
        .find(|entry| entry.starts_with("reenter:"))
        .expect("the action recorded the inner answer");
    assert!(inner.contains("busy"), "{inner}");
    assert!(settings_stats("settings_counts").is_ok());
}

#[test]
fn a_stats_call_before_start_says_the_gadget_is_not_started() {
    fakes_fresh();
    let error = settings_stats("settings_counts").expect_err("not started");
    assert!(error.contains("not started"), "{error}");
}

#[test]
fn the_wiring_forwards_a_stats_call_and_a_settings_action() {
    start_counter();
    let rows = <CounterWiring as GadgetEventsGuest>::stats(crate::test_support::wire_stats(
        "settings_counts",
    ))
    .expect("known item");
    assert_eq!(rows_of(&rows).len(), 1);
    let update =
        <CounterWiring as GadgetEventsGuest>::update(crate::test_support::wire_update(vec![
            wit_events::GadgetEvent::SettingsAction("settings_fail".into()),
        ]))
        .expect("the update succeeds");
    assert_eq!(shown_messages(&update), ["clear failed"]);
}

// =========================================================
// The harness
// =========================================================

#[test]
fn the_harness_starts_and_drives_a_gadget() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(&mut counter, GadgetEvent::Msg(Msg::Bump));
    assert!(cmd.effects().is_empty());
    let (response, _) = testing::query(&counter, "q");
    assert_eq!(titles(&response), ["count 1 prefix None"]);
    let (response, _) = testing::query_with_prefix(&counter, "=", "q");
    assert_eq!(titles(&response), ["count 1 prefix Some(\"=\")"]);
    let stats = testing::stats(&counter, "counts").expect("known item");
    assert_eq!(
        serde_json::Value::from(stats),
        serde_json::json!({"rows": [{"label": "Count", "value": "1"}]})
    );
    assert!(testing::stats(&counter, "other").is_err());
    let catalog = testing::catalog(&counter);
    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog[0].key(), "counter");
    let count = testing::with_gadget(&mut counter, |gadget| gadget.count);
    assert_eq!(count, 1);
}

#[test]
fn the_harness_hands_back_the_effects_of_an_action() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(&mut counter, GadgetEvent::Msg(Msg::Dismiss));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}

#[test]
fn the_harness_delivers_a_settings_action_and_hands_back_its_message() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(
        &mut counter,
        GadgetEvent::SettingsAction("settings_fail".into()),
    );
    assert_eq!(cmd.effects(), [Effect::ShowMessage("clear failed".into())]);
    let cmd = testing::update(
        &mut counter,
        GadgetEvent::SettingsAction("settings_plain".into()),
    );
    assert!(cmd.effects().is_empty());
    assert_eq!(
        with_gadget::<Counter, _>(|counter| counter.seen.clone()).expect("started"),
        [
            "settings-action:settings_fail",
            "settings-action:settings_plain"
        ]
    );
}

#[test]
#[should_panic(expected = "dismiss")]
fn the_harness_fails_a_test_when_a_settings_action_asks_for_dismiss() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let _ = testing::update(
        &mut counter,
        GadgetEvent::SettingsAction("settings_dismiss".into()),
    );
}

#[test]
#[should_panic(expected = "next to the open-settings effect")]
fn the_harness_fails_a_test_when_a_settings_action_returns_a_message_beside_an_effect() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let _ = testing::update(
        &mut counter,
        GadgetEvent::SettingsAction("settings_message_and_settings".into()),
    );
}

#[test]
#[should_panic(expected = "dismiss")]
fn the_harness_fails_a_test_when_a_setting_change_asks_for_an_effect() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let _ = testing::update(
        &mut counter,
        GadgetEvent::SettingChanged {
            key: "dismiss".into(),
            value: serde_json::json!(1),
        },
    );
}

#[test]
#[should_panic(expected = "dismiss")]
fn the_harness_fails_a_test_when_a_search_asks_for_an_effect() {
    fakes_fresh();
    let counter = testing::start::<Counter>().expect("starts");
    let _ = testing::query(&counter, "dismiss");
}

#[test]
#[should_panic(expected = "dismiss")]
fn the_harness_fails_a_test_when_a_start_asks_for_an_effect() {
    fakes_fresh();
    let _ = testing::start::<DismissesAtStart>();
}

#[test]
#[should_panic(expected = "shortcut")]
fn the_harness_fails_a_test_when_a_shortcut_asks_for_what_the_host_drops() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let _ = testing::update(&mut counter, GadgetEvent::Shortcut("dismiss".into()));
}

#[test]
fn the_harness_lets_a_shortcut_ask_for_what_the_host_honours() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(&mut counter, GadgetEvent::Shortcut("open-settings".into()));
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

#[test]
#[should_panic(expected = "does not survive")]
fn the_harness_fails_a_test_when_a_message_cannot_be_decoded_again() {
    fakes_fresh();
    let mut gadget = testing::start::<LossyGadget>().expect("starts");
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Lossy::Lost));
}

#[test]
#[should_panic(expected = "does not survive")]
fn the_harness_fails_a_test_when_a_row_carries_a_message_that_cannot_be_decoded_again() {
    fakes_fresh();
    let gadget = testing::start::<LossyGadget>().expect("starts");
    let _ = testing::query(&gadget, "q");
}

#[test]
#[should_panic(expected = "does not survive")]
fn the_harness_fails_a_test_when_a_catalog_action_cannot_be_decoded_again() {
    fakes_fresh();
    let gadget = testing::start::<LossyCatalogGadget>().expect("starts");
    let _ = testing::catalog(&gadget);
}

#[test]
#[should_panic(expected = "show_message")]
fn the_harness_fails_a_test_when_an_action_shows_a_message_next_to_another_effect() {
    fakes_fresh();
    let mut gadget = testing::start::<Counter>().expect("starts");
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Both));
}

#[test]
#[should_panic(expected = "show_message")]
fn the_harness_fails_a_test_when_a_shortcut_shows_a_message_next_to_another_effect() {
    fakes_fresh();
    let mut gadget = testing::start::<Counter>().expect("starts");
    let _ = testing::update(&mut gadget, GadgetEvent::Shortcut("both".into()));
}

#[test]
fn the_harness_lets_a_shortcut_show_a_message_alone() {
    fakes_fresh();
    let mut gadget = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(&mut gadget, GadgetEvent::Shortcut("fail".into()));
    assert_eq!(cmd.effects(), [Effect::ShowMessage("no network".into())]);
}

#[test]
fn the_harness_lets_an_action_show_a_message_alone() {
    fakes_fresh();
    let mut gadget = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Show("boom".into())));
    assert_eq!(cmd.effects(), [Effect::ShowMessage("boom".into())]);
}

#[test]
fn the_harness_lets_the_message_of_a_setting_change_or_a_shortcut_stand_next_to_nothing_else() {
    fakes_fresh();
    let mut gadget = testing::start::<Counter>().expect("starts");
    let cmd = testing::update(&mut gadget, GadgetEvent::Shortcut("open-settings".into()));
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

#[test]
fn the_harness_lets_a_message_that_survives_pass() {
    fakes_fresh();
    let mut gadget = testing::start::<LossyGadget>().expect("starts");
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(Lossy::Fine));
}

#[test]
fn a_restart_stops_the_gadget_and_starts_a_fresh_one_on_the_same_fakes() {
    fakes_fresh();
    let mut counter = testing::start::<Counter>().expect("starts");
    crate::clipboard::write(
        &[crate::clipboard::ClipItem::text("kept")],
        crate::clipboard::WriteMarks::default(),
    )
    .expect("recorded");
    let _ = testing::update(&mut counter, GadgetEvent::Msg(Msg::Bump));
    testing::restart(&mut counter).expect("restarts");
    assert_eq!(stops(), 1);
    assert_eq!(testing::with_gadget(&mut counter, |gadget| gadget.count), 0);
    assert_eq!(
        testing::clipboard_text().as_deref(),
        Some("kept"),
        "the fakes were not reset"
    );
}

#[test]
fn a_start_resets_the_fakes_and_stops_the_gadget_that_was_held() {
    fakes_fresh();
    let _first = testing::start::<Counter>().expect("starts");
    crate::clipboard::write(
        &[crate::clipboard::ClipItem::text("old")],
        crate::clipboard::WriteMarks::default(),
    )
    .expect("recorded");
    let _second = testing::start::<Counter>().expect("starts again");
    assert_eq!(stops(), 1);
    assert_eq!(testing::clipboard_text(), None);
}

#[test]
fn a_start_can_seed_the_fakes_before_the_gadget_starts() {
    fakes_fresh();
    struct ReadsSetting;
    impl Gadget for ReadsSetting {
        type Msg = Msg;
        fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
            if crate::settings::get_or("ready", false) {
                Ok((ReadsSetting, Cmd::none()))
            } else {
                Err("not ready".into())
            }
        }
    }
    without_views!(ReadsSetting);
    assert!(testing::start::<ReadsSetting>().is_err());
    let started = testing::start_with::<ReadsSetting>(|fakes| fakes.set_setting("ready", "true"));
    assert!(started.is_ok());
    stop();
}

#[test]
fn a_start_reads_the_manifest_of_the_directory_it_is_given() {
    fakes_fresh();
    testing::start_from::<Quiet>(&fixture("settings-seed")).expect("starts");
    assert_eq!(crate::settings::get::<u32>("retention_days"), Some(30));
    stop();
}

#[test]
fn a_bundled_gadget_whose_prefixes_differ_from_bundled_toml_fails_to_start() {
    fakes_fresh();
    let error = testing::start_from::<Quiet>(&fixture("bundled-prefixes/listed"))
        .err()
        .expect("bundled.toml lists `=` for the gadget");
    assert!(
        error.contains("bundled.toml") && error.contains("\"=\""),
        "the list and its entry are named: {error}"
    );
}

#[test]
fn a_manifest_with_prefixes_fails_to_start_with_the_hosts_wording() {
    fakes_fresh();
    let dir = fixture("manifest-prefixes");
    let error = testing::start_from::<Prefixed>(&dir)
        .err()
        .expect("the host refuses the key");
    assert_eq!(
        error,
        format!(
            "the host refuses {}: `[gadget] prefixes` is gone from the manifest: list the \
             prefixes in the gadget's code (`Gadget::PREFIXES`)",
            dir.join("manifest.toml").display()
        )
    );
}

#[test]
fn a_bundled_gadget_whose_prefixes_match_bundled_toml_starts() {
    fakes_fresh();
    testing::start_from::<Prefixed>(&fixture("bundled-prefixes/listed"))
        .expect("the gadget's PREFIXES are the listed ones");
    stop();
}

#[test]
fn a_bundled_gadget_whose_view_prefix_is_not_listed_fails_to_start() {
    fakes_fresh();
    let error = testing::start_from::<PrefixedWithView>(&fixture("bundled-view-prefixes/lacking"))
        .err()
        .expect("bundled.toml lists only `=` for the gadget");
    assert!(
        error.contains("[\"=\", \"v \"]") && error.contains("[\"=\"]"),
        "both lists are named: {error}"
    );
}

#[test]
fn a_bundled_gadget_whose_search_and_view_prefixes_are_listed_starts() {
    fakes_fresh();
    testing::start_from::<PrefixedWithView>(&fixture("bundled-view-prefixes/complete"))
        .expect("bundled.toml lists both prefixes");
    stop();
}

#[test]
fn a_gadget_without_a_bundled_list_beside_it_is_not_checked() {
    fakes_fresh();
    testing::start_from::<Prefixed>(&fixture("no-migrations"))
        .expect("nothing lists prefixes for it");
    stop();
}

// =========================================================
// The table of honoured effects
// =========================================================

/// Every entry point against every effect, cell by cell. The host's judge
/// asks the same table, `Effect::honoured_in`, so a change to the table
/// shows here for both.
#[test]
fn each_entry_point_honours_exactly_the_effects_of_the_host_table() {
    use torchsnap_gadget_ui::ViewRequest;

    let effects = [
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("v")),
        Effect::OpenSettings,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::RerunQuery,
        Effect::ReportProblem("p".into()),
        Effect::ClearProblem,
    ];
    let honoured_by = |entry: Entry| -> Vec<&'static str> {
        effects
            .iter()
            .filter(|effect| honoured(entry, effect))
            .map(Effect::name)
            .collect()
    };
    let wide = ["rerun-query", "report-problem", "clear-problem"];

    assert_eq!(
        honoured_by(Entry::Result),
        [
            "dismiss",
            "open-view",
            "open-settings",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
    assert_eq!(
        honoured_by(Entry::Shortcut),
        [
            "open-view",
            "open-settings",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
    assert_eq!(
        honoured_by(Entry::SettingsAction),
        [
            "open-settings",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
    assert_eq!(
        honoured_by(Entry::Task),
        [
            "dismiss",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
    for entry in [Entry::Start, Entry::Setting, Entry::Tick, Entry::Unstamped] {
        assert_eq!(honoured_by(entry), wide, "{}", entry.name());
    }
    assert!(honoured_by(Entry::Search).is_empty());
}

without_views!(
    DismissesAtStart,
    FailsToStart,
    LossyCatalogGadget,
    LossyGadget,
    Prefixed,
    Quiet
);

#[test]
fn a_clipboard_change_has_the_standing_of_a_timer() {
    assert_eq!(Entry::ClipboardChange.standing(), Entry::Tick.standing());
}
