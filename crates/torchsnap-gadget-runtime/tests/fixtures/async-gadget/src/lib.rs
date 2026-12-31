// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Async test gadget
//
// Starts requests from tasks on command. Every action is
// `{"Do":"<mode>"}`; the modes are listed in the README. What
// happened is kept in `log` and answered by the `log` stats item.
// =========================================================

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Do(String),
    Done(String),
    FastTick,
}

struct AsyncGadget {
    log: Vec<String>,
    timers: u32,
    /// Period of the `fast` timer in milliseconds, 0 for none.
    fast_ms: u32,
}

/// A future that is ready to run again after each of its first `polls`
/// polls, so it outlasts the SDK's round bound of one call.
struct Spin {
    polls: u32,
}

impl Future for Spin {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.polls == 0 {
            return Poll::Ready(());
        }
        self.polls -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

const HOUR: Duration = Duration::from_secs(3600);

/// Fetches `url` and says what came back.
async fn get(url: &str) -> String {
    match http::fetch(http::Request::get(url)).await {
        Ok(response) => format!("http {}", response.status),
        Err(error) => format!("http error {error}"),
    }
}

impl AsyncGadget {
    fn begin(&mut self, mode: &str) -> Cmd<Msg> {
        let (verb, argument) = mode.split_once(':').unwrap_or((mode, ""));
        match verb {
            "sleep-dismiss" => Cmd::task("short", async {
                let _ = time::sleep(Duration::from_millis(100)).await;
                Msg::Done("slept".into())
            }),
            "sleep-refresh" => Cmd::task("short", async {
                let _ = time::sleep(Duration::from_millis(100)).await;
                Msg::Done("slept refresh".into())
            }),
            "sleep-long" => Cmd::task("long", async {
                let _ = time::sleep(HOUR).await;
                Msg::Done("long slept".into())
            }),
            "cancel-long" => Cmd::cancel("long"),
            "sleeps" => {
                let count: u32 = argument.parse().unwrap_or(0);
                Cmd::batch((0..count).map(|index| {
                    Cmd::task(format!("sleep{index}"), async move {
                        match time::sleep(HOUR).await {
                            Err(RequestError::Rejected(_)) => {
                                Msg::Done(format!("sleep {index} rejected"))
                            }
                            _ => Msg::Done(format!("sleep {index} ended")),
                        }
                    })
                }))
            }
            "http" => {
                let url = argument.to_owned();
                Cmd::task("http", async move { Msg::Done(get(&url).await) })
            }
            "http-twice" => {
                let url = argument.to_owned();
                Cmd::task("twice", async move {
                    let first = get(&url).await;
                    let second = get(&url).await;
                    Msg::Done(format!("twice {first}, {second}"))
                })
            }
            "http-dismiss" => {
                let url = argument.to_owned();
                Cmd::task("http", async move { Msg::Done(format!("fetched {}", get(&url).await)) })
            }
            "sleep-then-http" => {
                let url = argument.to_owned();
                Cmd::task("sleep-then", async move {
                    let _ = time::sleep(Duration::from_millis(100)).await;
                    Msg::Done(format!("after sleep {}", get(&url).await))
                })
            }
            "command" => {
                let binary = argument.to_owned();
                Cmd::task("command", async move {
                    let result = command::run(binary.clone()).arg("hi").output().await;
                    Msg::Done(match result {
                        Ok(done) => format!("command {:?}", done.exit_code),
                        Err(error) => format!("command error {error}"),
                    })
                })
            }
            "metadata" => {
                let domain = argument.to_owned();
                Cmd::task("metadata", async move {
                    Msg::Done(match website_metadata::lookup(&domain).await {
                        Ok(_) => "metadata answered".to_owned(),
                        Err(error) => format!("metadata error {error}"),
                    })
                })
            }
            "refused-then-task" => Cmd::task("first", async {
                let result = command::run("/bin/not-allowed").output().await;
                Msg::Done(match result {
                    Err(RequestError::Rejected(StartError::Denied(_))) => {
                        "first rejected".to_owned()
                    }
                    _ => "first ran".to_owned(),
                })
            }),
            "problem" => Cmd::report_problem("it broke"),
            "refresh" => Cmd::rerun_query(),
            "timers" => {
                self.timers = argument.parse().unwrap_or(0);
                Cmd::none()
            }
            "fast-timer" => {
                self.fast_ms = argument.parse().unwrap_or(0);
                Cmd::none()
            }
            other => {
                self.log.push(format!("unknown mode {other}"));
                Cmd::none()
            }
        }
    }
}

impl Gadget for AsyncGadget {
    type Msg = Msg;

    const PREFIXES: &'static [&'static str] = &["as:"];

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let mut gadget = Self {
            log: Vec::new(),
            timers: 0,
            fast_ms: 0,
        };
        let mut commands = vec![Cmd::task("boot", async { Msg::Done("booted".into()) })];
        // A request that starts while the gadget starts and finishes after
        // it, for the test that turns this setting on.
        if settings::get("nap-at-start") == Some(true) {
            commands.push(gadget.begin("sleep-refresh"));
        }
        Ok((gadget, Cmd::batch(commands)))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Do(mode)) => self.begin(&mode),
            GadgetEvent::SettingChanged { key, value } => {
                self.log.push(format!("setting {key}={value}"));
                Cmd::none()
            }
            GadgetEvent::Shortcut(id) => {
                self.log.push(format!("shortcut {id}"));
                Cmd::none()
            }
            GadgetEvent::SettingsAction(item) => {
                self.log.push(format!("settings action {item}"));
                match item.as_str() {
                    "fails" => Cmd::show_message("the action failed"),
                    _ => Cmd::none(),
                }
            }
            // The boot task is not part of what the tests read from the log.
            GadgetEvent::Msg(Msg::Done(text)) if text == "booted" => Cmd::rerun_query(),
            GadgetEvent::Msg(Msg::Done(text)) => {
                self.log.push(text.clone());
                match text.as_str() {
                    "slept" => Cmd::dismiss(),
                    fetched if fetched.starts_with("fetched ") => Cmd::dismiss(),
                    "slept refresh" => Cmd::rerun_query(),
                    "first rejected" => Cmd::task("second", async {
                        let _ = time::sleep(HOUR).await;
                        Msg::Done("second slept".into())
                    }),
                    _ => Cmd::none(),
                }
            }
            GadgetEvent::Msg(Msg::FastTick) => Cmd::rerun_query(),
            _ => Cmd::none(),
        }
    }

    fn subscriptions(&self) -> Vec<Sub<Msg>> {
        let mut subscriptions: Vec<Sub<Msg>> = (0..self.timers)
            .map(|index| {
                Sub::every(
                    format!("t{index}"),
                    HOUR,
                    Msg::Done(format!("tick t{index}")),
                )
            })
            .collect();
        if self.fast_ms != 0 {
            subscriptions.push(
                Sub::every(
                    "fast",
                    Duration::from_millis(u64::from(self.fast_ms)),
                    Msg::FastTick,
                )
                .exactly(),
            );
        }
        subscriptions
    }

    /// The query `spin` starts a task that needs more rounds than one call
    /// runs, so the search answers with a wish to be called again.
    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let query = request.query.as_str();
        if query != "spin" {
            return (QueryResponse::nothing(), Cmd::none());
        }
        (
            QueryResponse::nothing(),
            Cmd::task("spin", async {
                Spin { polls: 100 }.await;
                Msg::Done("spun".into())
            }),
        )
    }

    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        if item != "log" {
            return StatsReply::unknown_item(item);
        }
        Ok(self
            .log
            .iter()
            .enumerate()
            .fold(StatsReply::new(), |reply, (index, line)| {
                reply.row(index.to_string(), line.clone())
            }))
    }
}

torchsnap_gadget_sdk::define_gadget!(AsyncGadget);
