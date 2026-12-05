// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `gadget-events` calls of a gadget that starts tasks and subscribes
//! to timers, driven the way the host drives them: one `update` per batch
//! of events, a `completed` event when a request is done.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, QueryResponse, Sub};

use super::*;
use crate::exports::torchsnap::gadget::gadget_events::{
    GadgetEvent as Wit, GadgetUpdate, SettingChange,
};
use crate::http::{self, HttpRequest, HttpResponse};
use crate::http_types::HttpMethod;
use crate::testing::{self, Fakes, StartedRequest};
use crate::wit_ui_types::Effect as WitEffect;
use crate::{Gadget, StartContext, data, time};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    /// Fetch one url in a task; the message is the status.
    Fetch(String),
    /// Two fetches in a row in one task.
    FetchTwice,
    Fetched(u16),
    Both(u16, u16),
    /// A chain of tasks that each finish at once, `n` long.
    Chain(u32),
    Cancel(String),
    Dismiss,
    /// One command that asks for an extension nobody knows and for a line.
    Pair,
    Show(String),
    Refresh,
    Problem(String),
    Ticking(bool),
    Tock,
    Nap,
    Woke,
    /// A task that spawns a task under its own key while it runs.
    Replace,
    Settings,
}

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CANCELLED_AT_STOP: Cell<usize> = const { Cell::new(usize::MAX) };
}

fn log() -> Vec<String> {
    LOG.with(|log| log.borrow().clone())
}

fn note(line: impl Into<String>) {
    LOG.with(|log| log.borrow_mut().push(line.into()));
}

fn get(url: &str) -> HttpRequest {
    HttpRequest {
        url: url.to_owned(),
        method: HttpMethod::Get,
        headers: Vec::new(),
        body: None,
        timeout_ms: None,
        max_body_size: None,
        insecure_tls: false,
    }
}

fn ok(status: u16) -> Result<HttpResponse, crate::http_types::HttpError> {
    Ok(HttpResponse {
        status,
        headers: Vec::new(),
        body: Vec::new(),
    })
}

struct Probe {
    ticking: bool,
}

impl Gadget for Probe {
    type Msg = Msg;
    const PREFIXES: &'static [&'static str] = &["probe", "pb"];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let at_start = crate::settings::get_or("at_start", false);
        let cmd = if at_start {
            Cmd::task("start", async { Msg::Refresh })
        } else {
            Cmd::none()
        };
        Ok((Probe { ticking: false }, cmd))
    }

    fn stop(self) {
        CANCELLED_AT_STOP.with(|seen| seen.set(Fakes::current().cancelled_requests().len()));
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Fetch(url)) => Cmd::task("fetch", async move {
                let response = http::fetch(get(&url)).await;
                Msg::Fetched(response.map_or(0, |r| r.status))
            }),
            GadgetEvent::Msg(Msg::FetchTwice) => Cmd::task("twice", async {
                let first = http::fetch(get("https://a.test/1")).await;
                let second = http::fetch(get("https://a.test/2")).await;
                Msg::Both(
                    first.map_or(0, |r| r.status),
                    second.map_or(0, |r| r.status),
                )
            }),
            GadgetEvent::Msg(Msg::Fetched(status)) => {
                note(format!("fetched {status}"));
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Both(a, b)) => {
                note(format!("both {a} {b}"));
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Chain(0)) => {
                note("chain done");
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Chain(n)) => Cmd::task("chain", async move { Msg::Chain(n - 1) }),
            GadgetEvent::Msg(Msg::Cancel(key)) => Cmd::cancel(key),
            GadgetEvent::Msg(Msg::Dismiss) => Cmd::dismiss(),
            GadgetEvent::Msg(Msg::Show(text)) => Cmd::show_message(text),
            GadgetEvent::Msg(Msg::Refresh) => Cmd::rerun_query(),
            GadgetEvent::Msg(Msg::Problem(text)) => Cmd::report_problem(text),
            GadgetEvent::Msg(Msg::Ticking(on)) => {
                self.ticking = on;
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Tock) => {
                note("tock");
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Nap) => Cmd::task("nap", async {
                let _ = time::sleep(Duration::from_millis(10)).await;
                Msg::Woke
            }),
            GadgetEvent::Msg(Msg::Woke) => {
                note("woke");
                Cmd::rerun_query()
            }
            GadgetEvent::Msg(Msg::Replace) => Cmd::task("again", async {
                // The task replaces itself while it runs.
                crate::executor::spawn_tasks::<Msg>(
                    crate::executor::Owner::Gadget,
                    Cmd::task("again", async { Msg::Tock }).into_parts().1,
                );
                Msg::Fetched(1)
            }),
            GadgetEvent::Msg(Msg::Pair) => Cmd::batch([
                Cmd::extension("later", Vec::new()),
                Cmd::show_message("kept"),
            ]),
            GadgetEvent::Msg(Msg::Settings) => Cmd::none(),
            GadgetEvent::SettingsAction(item) if item == "quiet" => Cmd::none(),
            GadgetEvent::SettingsAction(item) => {
                note(format!("settings action {item}"));
                Cmd::batch([
                    Cmd::show_message("first"),
                    Cmd::show_message("second"),
                    Cmd::dismiss(),
                ])
            }
            GadgetEvent::SettingChanged { key, .. } => {
                note(format!("setting {key}"));
                Cmd::batch([Cmd::rerun_query(), Cmd::show_message("not here")])
            }
            _ => Cmd::none(),
        }
    }

    fn subscriptions(&self) -> Sub<Msg> {
        if self.ticking {
            Sub::every("tock", Duration::from_secs(1), Msg::Tock)
        } else {
            Sub::none()
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let query = request.query.as_str();
        match query {
            "chain" => (
                QueryResponse::nothing(),
                Cmd::task("chain", async { Msg::Chain(200) }),
            ),
            "fetch" => (
                QueryResponse::nothing(),
                Cmd::task("fetch", async {
                    Msg::Fetched(
                        http::fetch(get("https://a.test/s"))
                            .await
                            .map_or(0, |r| r.status),
                    )
                }),
            ),
            "refresh" => (
                QueryResponse::nothing(),
                Cmd::task("refresh", async { Msg::Refresh }),
            ),
            _ => (QueryResponse::nothing(), Cmd::none()),
        }
    }
}

fn fresh() -> testing::TestGadget<Probe> {
    LOG.with(|log| log.borrow_mut().clear());
    CANCELLED_AT_STOP.with(|seen| seen.set(usize::MAX));
    testing::start_with::<Probe>(|_| {}).expect("the probe starts")
}

fn action(msg: &Msg) -> Wit {
    Wit::Action(data::encode(msg).expect("a message encodes"))
}

fn update(events: Vec<Wit>) -> GadgetUpdate {
    gadget_events_update::<Probe>(crate::adapter::wire_update(events)).expect("the update succeeds")
}

fn effect_names(update: &GadgetUpdate) -> Vec<&'static str> {
    update
        .effects
        .iter()
        .flatten()
        .map(|effect| match effect {
            WitEffect::Dismiss => "dismiss",
            WitEffect::ShowMessage(_) => "show-message",
            WitEffect::RerunQuery => "rerun-query",
            WitEffect::ReportProblem(_) => "report-problem",
            WitEffect::ClearProblem => "clear-problem",
            _ => "other",
        })
        .collect()
}

fn only_http_request() -> u64 {
    let started = Fakes::current().started_requests();
    let [(id, StartedRequest::Http(_))] = started.as_slice() else {
        panic!("one http request expected, got {}", started.len());
    };
    *id
}

#[test]
fn a_task_started_by_an_action_delivers_its_message_when_its_request_completes() {
    let _gadget = fresh();
    update(vec![action(&Msg::Fetch("https://a.test/x".into()))]);
    let id = only_http_request();
    assert!(log().is_empty(), "the task still waits");

    Fakes::current().finish_http(id, ok(200));
    update(vec![Wit::Completed(id)]);

    assert_eq!(log(), ["fetched 200"]);
}

#[test]
fn two_requests_in_one_task_run_one_after_the_other() {
    let _gadget = fresh();
    update(vec![action(&Msg::FetchTwice)]);
    assert_eq!(Fakes::current().started_requests().len(), 1);

    Fakes::current().finish_http(1, ok(201));
    update(vec![Wit::Completed(1)]);
    assert_eq!(
        Fakes::current().started_requests().len(),
        2,
        "the second request starts in the call that delivered the first"
    );
    assert!(log().is_empty());

    Fakes::current().finish_http(2, ok(202));
    update(vec![Wit::Completed(2)]);
    assert_eq!(log(), ["both 201 202"]);
}

#[test]
fn a_task_that_finishes_at_once_delivers_its_message_before_the_next_event() {
    let _gadget = fresh();

    let result = update(vec![action(&Msg::Chain(3)), action(&Msg::Dismiss)]);

    assert_eq!(log(), ["chain done"]);
    assert_eq!(effect_names(&result), ["dismiss"]);
    assert!(!result.wake_gadget);
}

#[test]
fn a_chain_longer_than_the_round_bound_asks_for_another_call_until_it_ends() {
    let _gadget = fresh();

    let first = update(vec![action(&Msg::Chain(200))]);
    assert!(first.wake_gadget, "64 rounds are not enough for 200 links");
    assert!(log().is_empty());

    let mut calls = 1;
    let mut wake = first.wake_gadget;
    while wake {
        wake = update(Vec::new()).wake_gadget;
        calls += 1;
        assert!(calls < 10, "the chain does not end");
    }
    assert_eq!(log(), ["chain done"]);
    assert_eq!(calls, 4, "200 links take 64 rounds three times and 8 more");
}

#[test]
fn a_task_started_in_a_search_that_outlasts_the_round_bound_gets_a_later_call() {
    let _gadget = fresh();

    let response = super::query::<Probe>(crate::adapter::wire_request("chain", None));

    assert!(wakes(&response), "the answer asks the host to call update");
    assert!(response.results.is_none(), "and takes no part in the list");
    assert!(log().is_empty());

    // No user event: the host's wake is the only reason for the calls.
    let mut calls = 0;
    loop {
        let result = update(Vec::new());
        calls += 1;
        if !result.wake_gadget {
            break;
        }
        assert!(calls < 10, "the chain does not end");
    }
    assert_eq!(log(), ["chain done"]);
}

#[test]
fn a_search_whose_tasks_wait_on_the_host_needs_no_wake() {
    let _gadget = fresh();

    let response = super::query::<Probe>(crate::adapter::wire_request("fetch", None));

    assert!(!wakes(&response));
    assert!(response.results.is_none() && response.inline.is_none());
    assert_eq!(Fakes::current().started_requests().len(), 1);
}

#[test]
fn a_new_task_under_a_running_key_cancels_the_old_one_once() {
    let _gadget = fresh();
    update(vec![action(&Msg::Fetch("https://a.test/1".into()))]);
    let first = only_http_request();

    update(vec![action(&Msg::Fetch("https://a.test/2".into()))]);

    assert_eq!(Fakes::current().cancelled_requests(), [first]);
    // A completion of the replaced request finds nothing waiting.
    Fakes::current().finish_http(first, ok(200));
    update(vec![Wit::Completed(first)]);
    assert!(log().is_empty());
    assert_eq!(Fakes::current().cancelled_requests(), [first]);
}

#[test]
fn cancel_stops_the_task_under_its_key_and_its_request() {
    let _gadget = fresh();
    update(vec![action(&Msg::Fetch("https://a.test/1".into()))]);
    let id = only_http_request();

    update(vec![action(&Msg::Cancel("fetch".into()))]);

    assert_eq!(Fakes::current().cancelled_requests(), [id]);
}

#[test]
fn cancelling_a_key_nothing_runs_under_does_nothing() {
    let _gadget = fresh();

    let result = update(vec![action(&Msg::Cancel("nothing".into()))]);

    assert!(Fakes::current().cancelled_requests().is_empty());
    assert!(result.effects.is_empty());
}

#[test]
fn a_task_that_replaces_itself_while_it_runs_does_not_borrow_twice() {
    let _gadget = fresh();

    let result = update(vec![action(&Msg::Replace)]);

    // The first task's message and the second task's both arrive.
    assert_eq!(log(), ["fetched 1", "tock"]);
    assert!(!result.wake_gadget);
}

#[test]
fn a_sleep_is_a_request_the_host_finishes() {
    let _gadget = fresh();
    update(vec![action(&Msg::Nap)]);
    let started = Fakes::current().started_requests();
    let [(id, StartedRequest::Sleep(milliseconds))] = started.as_slice() else {
        panic!("one sleep expected");
    };
    assert_eq!(*milliseconds, 50, "the host rounds a sleep up to 50 ms");

    Fakes::current().finish_sleep(*id);
    let result = update(vec![Wit::Completed(*id)]);

    assert_eq!(log(), ["woke"]);
    assert_eq!(effect_names(&result), ["rerun-query"]);
}

#[test]
fn effects_of_all_events_come_back_in_order_and_only_the_honoured_ones() {
    let _gadget = fresh();

    let result = update(vec![
        action(&Msg::Refresh),
        Wit::SettingChanged(SettingChange {
            key: "units".into(),
            value: "\"metric\"".into(),
        }),
        action(&Msg::Problem("daemon gone".into())),
    ]);

    // The setting handler asked for rerun-query (kept) and
    // show-message (dropped: a setting change has no one to show it to).
    assert_eq!(
        effect_names(&result),
        ["rerun-query", "rerun-query", "report-problem"]
    );
    assert_eq!(log(), ["setting units"]);
}

#[test]
fn a_settings_action_shows_one_message_and_a_blank_one_becomes_the_generic_failure() {
    let _gadget = fresh();

    let result = update(vec![Wit::SettingsAction("refresh".into())]);

    assert_eq!(
        result
            .effects
            .iter()
            .flatten()
            .filter_map(|effect| match effect {
                WitEffect::ShowMessage(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        ["first"]
    );
    // `Dismiss` has no meaning in the settings window: dropped by the gate.
    assert_eq!(effect_names(&result), ["show-message"]);
}

#[test]
fn a_message_that_cannot_be_decoded_fails_a_call_with_one_event() {
    let _gadget = fresh();

    let error = gadget_events_update::<Probe>(crate::adapter::wire_update(vec![Wit::Action(
        "{not json".into(),
    )]))
    .expect_err("a lone undecodable action is the caller's failure");

    assert!(error.starts_with("command decode"), "{error}");
}

#[test]
fn a_message_that_cannot_be_decoded_costs_only_its_own_event_in_a_batch() {
    let _gadget = fresh();

    let result = update(vec![Wit::Action("{not json".into()), action(&Msg::Dismiss)]);

    assert_eq!(effect_names(&result), ["dismiss"]);
}

#[test]
fn a_setting_value_that_is_not_json_is_dropped() {
    let _gadget = fresh();

    let error =
        gadget_events_update::<Probe>(crate::adapter::wire_update(vec![Wit::SettingChanged(
            SettingChange {
                key: "units".into(),
                value: "{".into(),
            },
        )]))
        .expect_err("a lone bad setting is reported");

    assert!(error.contains("units"), "{error}");
    assert!(log().is_empty());
}

#[test]
fn the_subscriptions_of_the_gadget_come_back_with_every_update() {
    let _gadget = fresh();
    assert!(update(Vec::new()).subscriptions.is_empty());

    let result = update(vec![action(&Msg::Ticking(true))]);

    assert!(matches!(
        result.subscriptions.as_slice(),
        [crate::wit_ui_types::Subscription::Every(timer)]
            if timer.key == "tock" && timer.interval_ms == 1000
    ));
}

#[test]
fn a_tick_runs_the_message_of_its_timer_and_a_tick_of_a_removed_timer_is_ignored() {
    let _gadget = fresh();
    update(vec![action(&Msg::Ticking(true))]);

    update(vec![Wit::Tick("tock".into())]);
    assert_eq!(log(), ["tock"]);

    update(vec![action(&Msg::Ticking(false))]);
    update(vec![Wit::Tick("tock".into())]);
    assert_eq!(log(), ["tock"], "the timer left the list");
}

#[test]
fn an_unknown_extension_event_is_ignored() {
    let _gadget = fresh();

    let result = update(vec![Wit::Extension(crate::wit_ui_types::Extension {
        kind: "later".into(),
        args: Vec::new(),
    })]);

    assert!(result.effects.is_empty());
}

#[test]
fn the_effects_of_start_and_of_its_tasks_wait_for_the_first_update() {
    LOG.with(|log| log.borrow_mut().clear());
    runtime::stop();
    testing::fakes().set_setting("at_start", "true");
    super::enable::<Probe>().expect("enable runs the tasks of start");

    let first = update(Vec::new());

    assert_eq!(effect_names(&first), ["rerun-query"]);
    let second = update(Vec::new());
    assert!(
        second.effects.is_empty(),
        "held effects are handed out once"
    );
}

#[test]
fn disable_cancels_the_requests_of_the_tasks_before_the_gadget_stops() {
    let _gadget = fresh();
    update(vec![action(&Msg::Fetch("https://a.test/1".into()))]);

    super::disable::<Probe>();

    assert_eq!(Fakes::current().cancelled_requests().len(), 1);
    assert_eq!(
        CANCELLED_AT_STOP.with(Cell::get),
        1,
        "the request was cancelled before `stop` ran"
    );
}

#[test]
fn describe_reports_the_prefixes_of_the_gadget() {
    let info = describe::<Probe>();

    assert_eq!(info.prefixes, ["probe", "pb"]);
    assert!(info.props.is_empty());
}

#[test]
fn an_event_for_a_gadget_that_is_not_started_is_a_failed_call() {
    runtime::stop();

    let error =
        gadget_events_update::<Probe>(crate::adapter::wire_update(vec![action(&Msg::Dismiss)]))
            .expect_err("a lone event nobody can run is the caller's failure");

    assert_eq!(error, "gadget is not started");
}

#[test]
fn an_event_of_a_batch_for_a_gadget_that_is_not_started_costs_only_itself() {
    runtime::stop();

    let result = gadget_events_update::<Probe>(crate::adapter::wire_update(vec![
        action(&Msg::Dismiss),
        action(&Msg::Dismiss),
    ]))
    .expect("a batch is not failed by its events");

    assert!(result.effects.is_empty());
}

#[test]
fn a_lone_event_that_cannot_be_decoded_leaves_the_held_effects_for_the_next_update() {
    let _gadget = fresh();
    runtime::hold(vec![vec![torchsnap_gadget_ui::Effect::RerunQuery]]);

    gadget_events_update::<Probe>(crate::adapter::wire_update(vec![Wit::Action(
        "{not json".into(),
    )]))
    .expect_err("a lone undecodable action fails");

    assert_eq!(effect_names(&update(Vec::new())), ["rerun-query"]);
}

#[test]
fn a_lone_event_that_finds_no_gadget_leaves_the_held_effects_for_the_next_update() {
    let _gadget = fresh();
    runtime::stop();
    runtime::hold(vec![vec![torchsnap_gadget_ui::Effect::RerunQuery]]);
    assert!(
        gadget_events_update::<Probe>(crate::adapter::wire_update(vec![action(&Msg::Dismiss)]))
            .is_err()
    );

    assert_eq!(effect_names(&update(Vec::new())), ["rerun-query"]);
}

#[test]
fn held_effects_do_not_become_the_effects_of_a_lone_settings_action() {
    let _gadget = fresh();
    runtime::hold(vec![vec![torchsnap_gadget_ui::Effect::ShowMessage(
        "held".into(),
    )]]);

    let answer = update(vec![Wit::SettingsAction("quiet".into())]);

    assert!(
        effect_names(&answer).is_empty(),
        "the held message would show as the failure of the action: {:?}",
        effect_names(&answer)
    );
    assert_eq!(effect_names(&update(Vec::new())), ["show-message"]);
}

#[test]
fn held_effects_do_not_become_the_effects_of_a_lone_action_or_shortcut() {
    let _gadget = fresh();
    runtime::hold(vec![vec![torchsnap_gadget_ui::Effect::Dismiss]]);
    assert!(effect_names(&update(vec![action(&Msg::Settings)])).is_empty());

    assert!(effect_names(&update(vec![Wit::Shortcut("any".into())])).is_empty());

    assert_eq!(effect_names(&update(Vec::new())), ["dismiss"]);
}

#[test]
fn held_effects_stay_with_the_events_of_a_batch() {
    let _gadget = fresh();
    runtime::hold(vec![vec![torchsnap_gadget_ui::Effect::RerunQuery]]);

    let answer = update(vec![action(&Msg::Settings), action(&Msg::Settings)]);

    assert_eq!(effect_names(&answer), ["rerun-query"]);
}

#[test]
fn a_search_that_leaves_effects_for_the_next_update_asks_to_be_called() {
    let _gadget = fresh();

    let response = super::query::<Probe>(crate::adapter::wire_request("refresh", None));

    assert!(
        wakes(&response),
        "the held rerun-query needs an update to leave"
    );
    assert_eq!(effect_names(&update(Vec::new())), ["rerun-query"]);
}

/// Whether the answer asks the host to call the gadget again, by its
/// typed field alone: no property carries the request.
fn wakes(response: &wit_query::QueryResponse) -> bool {
    assert!(
        response.props.is_empty(),
        "the wake travels in its field: {:?}",
        response.props
    );
    response.wake_gadget
}

without_views!(Probe);

// ---- effects stay grouped by command --------------------------

#[test]
fn a_message_in_a_command_the_host_drops_does_not_take_the_first_slot() {
    use torchsnap_gadget_ui::Effect;
    let dropped = vec![
        Effect::ShowMessage("lost".into()),
        Effect::Extension {
            kind: "later".into(),
            args: Vec::new(),
        },
    ];
    let commands = vec![dropped.clone(), vec![Effect::ShowMessage("shown".into())]];
    // The host drops the first command whole, so the second one holds the
    // message the page shows.
    assert_eq!(
        super::one_failure(commands),
        [dropped, vec![Effect::ShowMessage("shown".into())]]
    );
}

#[test]
fn a_batched_command_keeps_its_parts_apart() {
    let _gadget = fresh();
    let update = update(vec![action(&Msg::Pair)]);
    assert_eq!(update.effects.len(), 2, "{:?}", update.effects);
    assert!(matches!(
        update.effects[0].as_slice(),
        [WitEffect::Extension(extension)] if extension.kind == "later"
    ));
    assert!(matches!(
        update.effects[1].as_slice(),
        [WitEffect::ShowMessage(text)] if text == "kept"
    ));
}

#[test]
fn a_two_event_batch_keeps_its_commands_apart() {
    let _gadget = fresh();
    let update = update(vec![
        action(&Msg::Show("a".into())),
        action(&Msg::Show("b".into())),
    ]);
    assert_eq!(update.effects.len(), 2, "{:?}", update.effects);
}

#[test]
fn a_held_command_stays_one_group() {
    let _gadget = fresh();
    runtime::hold(vec![vec![
        torchsnap_gadget_ui::Effect::RerunQuery,
        torchsnap_gadget_ui::Effect::ClearProblem,
    ]]);
    let update = update(Vec::new());
    assert!(matches!(
        update.effects.as_slice(),
        [group] if matches!(group.as_slice(), [WitEffect::RerunQuery, WitEffect::ClearProblem])
    ));
}
