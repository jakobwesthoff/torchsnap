// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The drivers that answer a gadget's pending requests, let time pass
//! and fire timers.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, Sub};

use super::*;
use crate::torchsnap::host::command_types::{CommandOptions, CommandResult};
use crate::torchsnap::host::http_types::{HttpError, HttpMethod, HttpRequest};
use crate::torchsnap::host::website_metadata::LookupResult;
use crate::website_metadata::Metadata;
use crate::{
    Gadget, GadgetEvent, RequestError, StartContext, command, http, time, website_metadata,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Get(String),
    GetTwice,
    Run(String),
    Lookup(String),
    Nap(u64),
    Report(String),
    /// What a gadget says without a user event behind it.
    Problem(String),
    /// The problem is solved.
    Solved,
    /// A task that sleeps a second and then clears the problem.
    NapThenSolve,
    /// A task that sleeps a second and then shows a message.
    NapThenSay,
    Ticking,
    Tock,
    /// A task that is dropped by a replacement.
    Slow,
    /// A task that sleeps one second three times in a row.
    NapChain,
    /// A task that needs this many polls, each of which wakes it again.
    Spin(u32),
}

/// A future that is ready to run again after each of its first `polls`
/// polls, so it outlasts the round bound of one drive.
struct Spin {
    polls: u32,
}

impl std::future::Future for Spin {
    type Output = ();

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        if self.polls == 0 {
            return std::task::Poll::Ready(());
        }
        self.polls -= 1;
        cx.waker().wake_by_ref();
        std::task::Poll::Pending
    }
}

struct Net {
    ticking: bool,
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

fn describe<E: std::fmt::Debug>(outcome: Result<String, RequestError<E>>) -> String {
    match outcome {
        Ok(text) => text,
        Err(RequestError::Rejected(why)) => format!("rejected: {why}"),
        Err(RequestError::Failed(error)) => format!("failed: {error:?}"),
    }
}

impl Gadget for Net {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Net { ticking: false }, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        let GadgetEvent::Msg(message) = event else {
            return Cmd::none();
        };
        match message {
            Msg::Get(url) => Cmd::task("get", async move {
                let outcome = http::fetch_async(get(&url))
                    .await
                    .map(|response| String::from_utf8_lossy(&response.body).into_owned());
                Msg::Report(describe(outcome))
            }),
            Msg::GetTwice => Cmd::task("twice", async {
                let first = http::fetch_async(get("https://a.test/1")).await;
                let second = http::fetch_async(get("https://a.test/2")).await;
                let text = |outcome: Result<crate::http::HttpResponse, _>| {
                    describe(outcome.map(|r| String::from_utf8_lossy(&r.body).into_owned()))
                };
                Msg::Report(format!("{} then {}", text(first), text(second)))
            }),
            Msg::Run(binary) => Cmd::task("run", async move {
                let options = CommandOptions {
                    args: vec!["-n".to_owned()],
                    cwd: None,
                    env: Vec::new(),
                    stdin: None,
                    timeout_ms: None,
                    max_output_bytes: None,
                };
                let outcome = command::run_async(&binary, options)
                    .await
                    .map(|result| String::from_utf8_lossy(&result.stdout).into_owned());
                Msg::Report(describe(outcome))
            }),
            Msg::Lookup(domain) => Cmd::task("lookup", async move {
                let outcome = website_metadata::lookup_async(&domain)
                    .await
                    .map(|metadata| match metadata {
                        Metadata::Unreachable => "unreachable".to_owned(),
                        Metadata::NoData => "no data".to_owned(),
                        _ => "found or pending".to_owned(),
                    });
                Msg::Report(describe(outcome))
            }),
            Msg::Nap(ms) => Cmd::task(format!("nap{ms}"), async move {
                let outcome = time::sleep(Duration::from_millis(ms)).await;
                Msg::Problem(format!("slept {ms}: {}", outcome.is_ok()))
            }),
            Msg::NapThenSay => Cmd::task("say", async {
                let _ = time::sleep(Duration::from_secs(1)).await;
                Msg::Report("woke".to_owned())
            }),
            Msg::Report(text) => Cmd::show_message(text),
            Msg::Problem(text) => Cmd::report_problem(text),
            Msg::Solved => Cmd::clear_problem(),
            Msg::NapThenSolve => Cmd::task("solve", async {
                let _ = time::sleep(Duration::from_secs(1)).await;
                Msg::Solved
            }),
            Msg::Ticking => {
                self.ticking = true;
                Cmd::none()
            }
            Msg::Tock => Cmd::refresh_search(),
            Msg::NapChain => Cmd::task("chain", async {
                for _ in 0..3 {
                    let _ = time::sleep(Duration::from_secs(1)).await;
                }
                Msg::Problem("chain done".to_owned())
            }),
            Msg::Spin(polls) => Cmd::task("spin", async move {
                Spin { polls }.await;
                Msg::Report("spun".to_owned())
            }),
            Msg::Slow => Cmd::task("get", async {
                let _ = http::fetch_async(get("https://a.test/slow")).await;
                Msg::Report("slow done".to_owned())
            }),
        }
    }

    fn subscriptions(&self) -> Sub<Msg> {
        if self.ticking {
            Sub::every("tock", Duration::from_secs(5), Msg::Tock)
        } else {
            Sub::none()
        }
    }
}

fn shown(cmd: &Cmd<Msg>) -> Vec<String> {
    cmd.effects()
        .iter()
        .filter_map(|effect| match effect {
            Effect::ShowMessage(text) | Effect::ReportProblem(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Run one message of the gadget, for the effects it does not need.
fn send(gadget: &mut TestGadget<Net>, message: Msg) {
    let _ = update(gadget, GadgetEvent::Msg(message));
}

fn started() -> TestGadget<Net> {
    start_with::<Net>(|_| {}).expect("the gadget starts")
}

fn grants_none() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grants-none")
}

#[test]
fn a_request_a_task_started_is_pending_with_its_kind_and_target() {
    let mut gadget = started();

    send(&mut gadget, Msg::Get("https://a.test/x".into()));
    send(&mut gadget, Msg::Nap(250));

    let waiting = pending();
    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].kind, RequestKind::Http);
    assert_eq!(waiting[0].target, "https://a.test/x");
    assert_eq!(waiting[1].kind, RequestKind::Sleep);
    assert_eq!(waiting[1].target, "250 ms");
    assert_eq!(waiting[0].to_string(), "http https://a.test/x");
}

#[test]
fn answering_by_url_wakes_the_task_and_returns_its_effects() {
    let mut gadget = started();
    send(&mut gadget, Msg::Get("https://a.test/x".into()));

    let cmd = answer_http(&mut gadget, "https://a.test/x", http_ok("hello"));

    assert_eq!(shown(&cmd), ["hello"]);
    assert!(pending().is_empty());
}

#[test]
fn answering_by_position_picks_among_the_requests_of_that_kind() {
    let mut gadget = started();
    send(&mut gadget, Msg::Nap(500));
    send(&mut gadget, Msg::Get("https://a.test/1".into()));
    send(&mut gadget, Msg::Run("pmset".into()));

    let cmd = answer_http(&mut gadget, 0, http_ok("one"));

    assert_eq!(shown(&cmd), ["one"]);
    let kinds: Vec<_> = pending().into_iter().map(|request| request.kind).collect();
    assert_eq!(kinds, [RequestKind::Sleep, RequestKind::Command]);
}

#[test]
fn http_ok_is_a_200_with_the_body() {
    let response = http_ok("body").expect("an ok response");

    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"body");
    assert!(response.headers.is_empty());
}

#[test]
fn an_error_answer_reaches_the_task_as_the_capabilitys_own_error() {
    let mut gadget = started();
    send(&mut gadget, Msg::Get("https://a.test/x".into()));

    let cmd = answer_http(&mut gadget, 0, Err(HttpError::Timeout));

    assert_eq!(shown(&cmd), ["failed: HttpError::Timeout"]);
}

#[test]
fn two_awaits_in_one_task_are_answered_in_order() {
    let mut gadget = started();
    send(&mut gadget, Msg::GetTwice);
    assert_eq!(pending().len(), 1, "the second request waits for the first");

    let first = answer_http(&mut gadget, 0, http_ok("a"));
    assert!(shown(&first).is_empty());
    assert_eq!(pending()[0].target, "https://a.test/2");
    let second = answer_http(&mut gadget, "https://a.test/2", http_ok("b"));

    assert_eq!(shown(&second), ["a then b"]);
}

#[test]
fn commands_and_lookups_are_answered_like_requests() {
    let mut gadget = started();
    send(&mut gadget, Msg::Run("pmset".into()));
    send(&mut gadget, Msg::Lookup("example.org".into()));

    let command = answer_command(
        &mut gadget,
        "pmset",
        Ok(CommandResult {
            exit_code: Some(0),
            signal: None,
            timed_out: false,
            stdout: b"awake".to_vec(),
            stderr: Vec::new(),
        }),
    );
    let lookup = answer_metadata(&mut gadget, 0, Ok(LookupResult::Unreachable));

    assert_eq!(shown(&command), ["awake"]);
    assert_eq!(shown(&lookup), ["unreachable"]);
}

#[test]
fn an_answer_for_a_request_nobody_started_fails_the_test_and_lists_what_waits() {
    let mut gadget = started();
    send(&mut gadget, Msg::Get("https://a.test/x".into()));

    let failure = catch_unwind(AssertUnwindSafe(|| {
        let _ = answer_http(&mut gadget, "https://other.test/", http_ok(""));
    }))
    .expect_err("no request to https://other.test/ waits");

    let text = failure
        .downcast_ref::<String>()
        .cloned()
        .expect("a formatted panic message");
    assert!(text.contains("https://other.test/"), "{text}");
    assert!(text.contains("http https://a.test/x"), "{text}");
}

#[test]
fn an_answer_of_the_wrong_kind_finds_no_request() {
    let mut gadget = started();
    send(&mut gadget, Msg::Nap(100));

    let failure = catch_unwind(AssertUnwindSafe(|| {
        let _ = answer_http(&mut gadget, 0, http_ok(""));
    }));

    assert!(failure.is_err(), "a sleep is no http request");
}

#[test]
fn a_start_the_manifest_does_not_grant_is_rejected_with_the_hosts_reason() {
    let mut gadget = start_from::<Net>(&grants_none()).expect("the gadget starts");

    let http = update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Get("https://a.test/x".into())),
    );
    let command = update(&mut gadget, GadgetEvent::Msg(Msg::Run("pmset".into())));
    let lookup = update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Lookup("example.org".into())),
    );

    // The task ran to the refusal at once, so its message was delivered
    // in the same call and nothing is left pending.
    assert!(
        shown(&http)[0].starts_with("rejected:"),
        "{:?}",
        shown(&http)
    );
    assert!(
        shown(&command)[0].starts_with("rejected:"),
        "{:?}",
        shown(&command)
    );
    assert!(
        shown(&lookup)[0].starts_with("rejected:"),
        "{:?}",
        shown(&lookup)
    );
    assert!(pending().is_empty());
}

#[test]
fn dropping_a_task_by_replacing_it_cancels_its_request_and_ends_its_wait() {
    let mut gadget = started();
    send(&mut gadget, Msg::Slow);
    let first = pending()[0].id;

    send(&mut gadget, Msg::Get("https://a.test/new".into()));

    assert_eq!(Fakes::current().cancelled_requests(), [first]);
    let waiting = pending();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].target, "https://a.test/new");
}

#[test]
fn elapse_finishes_the_sleeps_that_ran_out_earliest_first() {
    let mut gadget = started();
    send(&mut gadget, Msg::Nap(3000));
    send(&mut gadget, Msg::Nap(1000));

    let early = elapse(&mut gadget, Duration::from_millis(999));
    assert!(shown(&early).is_empty());
    assert_eq!(pending().len(), 2);

    let one = elapse(&mut gadget, Duration::from_millis(1));
    assert_eq!(shown(&one), ["slept 1000: true"]);
    assert_eq!(pending().len(), 1);

    let rest = elapse(&mut gadget, Duration::from_secs(60));
    assert_eq!(shown(&rest), ["slept 3000: true"]);
    assert!(pending().is_empty());
}

#[test]
fn one_elapse_finishes_a_chain_of_sleeps_the_way_the_host_would() {
    let mut gadget = started();
    send(&mut gadget, Msg::NapChain);

    let rest = elapse(&mut gadget, Duration::from_secs(3));

    assert_eq!(shown(&rest), ["chain done"]);
    assert!(pending().is_empty());
}

#[test]
fn an_elapse_that_ends_in_the_middle_of_a_chain_leaves_the_next_sleep_pending() {
    let mut gadget = started();
    send(&mut gadget, Msg::NapChain);

    let early = elapse(&mut gadget, Duration::from_millis(2500));

    assert!(shown(&early).is_empty());
    assert_eq!(pending().len(), 1, "the third sleep waits");
    let late = elapse(&mut gadget, Duration::from_millis(500));
    assert_eq!(shown(&late), ["chain done"]);
}

#[test]
fn a_chain_longer_than_the_round_bound_finishes_under_the_harness() {
    let mut gadget = started();

    let cmd = update(&mut gadget, GadgetEvent::Msg(Msg::Spin(70)));

    assert_eq!(shown(&cmd), ["spun"]);
}

#[test]
#[should_panic(expected = "the gadget keeps waking itself")]
fn a_gadget_that_never_stops_waking_itself_fails_the_test() {
    let mut gadget = started();

    let _ = update(&mut gadget, GadgetEvent::Msg(Msg::Spin(u32::MAX)));
}

#[test]
#[should_panic(
    expected = "the gadget asked for the `show-message` effect at the task message without a stamp entry point"
)]
fn a_message_a_sleep_ends_cannot_show_a_message_because_the_host_drops_it() {
    let mut gadget = started();
    send(&mut gadget, Msg::NapThenSay);

    let _ = elapse(&mut gadget, Duration::from_secs(1));
}

#[test]
fn a_gadget_clears_its_problem_from_an_action_and_from_a_message_without_a_stamp() {
    let mut gadget = started();

    let cleared = update(&mut gadget, GadgetEvent::Msg(Msg::Solved));
    assert_eq!(cleared.effects(), [Effect::ClearProblem]);

    send(&mut gadget, Msg::NapThenSolve);
    let cleared = elapse(&mut gadget, Duration::from_secs(1));
    assert_eq!(cleared.effects(), [Effect::ClearProblem]);
}

#[test]
fn a_sleep_below_the_floor_waits_the_floor() {
    let mut gadget = started();
    send(&mut gadget, Msg::Nap(1));
    assert_eq!(pending()[0].target, "50 ms");

    assert!(shown(&elapse(&mut gadget, Duration::from_millis(49))).is_empty());
    assert_eq!(
        shown(&elapse(&mut gadget, Duration::from_millis(1))),
        ["slept 1: true"]
    );
}

#[test]
fn a_timer_fires_by_its_key_and_an_unknown_key_fails_the_test() {
    let mut gadget = started();
    assert!(subscriptions(&gadget).entries().is_empty());
    send(&mut gadget, Msg::Ticking);
    assert_eq!(subscriptions(&gadget).entries().len(), 1);

    let cmd = tick(&mut gadget, "tock");
    assert_eq!(cmd.effects(), [Effect::RefreshSearch]);

    let failure = catch_unwind(AssertUnwindSafe(|| {
        let _ = tick(&mut gadget, "nope");
    }))
    .expect_err("no such timer");
    let text = failure
        .downcast_ref::<String>()
        .cloned()
        .expect("a formatted panic message");
    assert!(
        text.contains("tock"),
        "the subscribed timers are listed: {text}"
    );
}

#[test]
fn a_task_dropped_at_an_entry_point_that_runs_none_warns_by_key() {
    let fakes = fakes();
    let cmd = Cmd::<Msg>::task("orphan", async { Msg::Tock });

    let encoded = crate::effects::encode_cmd(cmd);

    assert!(encoded.is_empty());
    let warnings: Vec<String> = fakes
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, crate::logging::Level::Warn))
        .map(|record| record.message)
        .collect();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("orphan"), "{warnings:?}");
}
