// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SDK requests gadget
//
// Sleeps from `start` and fetches a URL on command or when the
// shortcut `ping` is pressed. The answer to a finished fetch is
// `dismiss`. It uses the `requests` import and no other
// capability, and its manifest declares no website metadata.
// =========================================================

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

/// Refused at once on any machine, so a test needs no server for the
/// shortcut's request to finish.
const NOWHERE: &str = "http://127.0.0.1:1/";

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Fetch(String),
    Done(String),
    Tick,
}

#[derive(Default)]
struct SdkRequests {
    /// Whether the timer runs.
    ticking: bool,
}

/// A task that fetches `url` and answers `Done("fetched ...")`.
fn fetch(key: &str, url: String) -> Cmd<Msg> {
    Cmd::task(key, async move {
        Msg::Done(match http::fetch(http::Request::get(url)).await {
            Ok(response) => format!("fetched http {}", response.status),
            Err(error) => format!("fetched http error {error}"),
        })
    })
}

impl Gadget for SdkRequests {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((
            Self::default(),
            Cmd::task("sleep", async {
                let _ = time::sleep(Duration::from_secs(3600)).await;
                Msg::Done("slept".into())
            }),
        ))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Fetch(url)) => fetch("fetch", url),
            GadgetEvent::Shortcut(_) => fetch("shortcut", NOWHERE.to_owned()),
            GadgetEvent::SettingsAction(item) if item == "timer" => {
                self.ticking = true;
                Cmd::none()
            }
            GadgetEvent::SettingsAction(_) => fetch("settings", NOWHERE.to_owned()),
            GadgetEvent::Msg(Msg::Tick) => {
                self.ticking = false;
                match clipboard::write(
                    &[clipboard::ClipItem::text("ticked")],
                    clipboard::WriteMarks::default(),
                ) {
                    Ok(()) => Cmd::none(),
                    Err(error) => Cmd::report_problem(error.to_string()),
                }
            }
            GadgetEvent::Msg(Msg::Done(text)) if text.starts_with("fetched") => {
                // The tests look at the clipboard for the outcome.
                let _ = clipboard::write(
                    &[clipboard::ClipItem::text("fetched")],
                    clipboard::WriteMarks::default(),
                );
                Cmd::dismiss()
            }
            _ => Cmd::none(),
        }
    }

    fn subscriptions(&self) -> Vec<Sub<Msg>> {
        if self.ticking {
            vec![Sub::every("tick", Duration::from_millis(100), Msg::Tick)]
        } else {
            Vec::new()
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(SdkRequests);
