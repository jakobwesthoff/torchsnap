// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SDK requests gadget
//
// Sleeps from `start` and fetches a URL on command or when the
// shortcut `ping` is pressed. A settings action answers the effect
// its name says. The answer to a finished fetch is
// `dismiss`. It uses the `requests` import and no other
// capability, and its manifest declares no website metadata.
// =========================================================

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::http_types::{HttpMethod, HttpRequest};
use torchsnap_gadget_sdk::prelude::*;

/// Refused at once on any machine, so a test needs no server for the
/// shortcut's request to finish.
const NOWHERE: &str = "http://127.0.0.1:1/";

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Fetch(String),
    Done(String),
}

struct SdkRequests;

/// A task that fetches `url` and answers `Done("fetched ...")`.
fn fetch(key: &str, url: String) -> Cmd<Msg> {
    Cmd::task(key, async move {
        let request = HttpRequest {
            url,
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: None,
            timeout_ms: None,
            max_body_size: None,
            insecure_tls: false,
        };
        Msg::Done(match http::fetch_async(request).await {
            Ok(response) => format!("fetched http {}", response.status),
            Err(error) => format!("fetched http error {error}"),
        })
    })
}

impl Gadget for SdkRequests {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((
            Self,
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
            GadgetEvent::SettingsAction(item) => match item.as_str() {
                "problem" => Cmd::report_problem("it broke"),
                "refresh" => Cmd::refresh_search(),
                "dismiss" => Cmd::dismiss(),
                "blank" => Cmd::show_message("  "),
                "two-messages" => Cmd::batch([
                    Cmd::show_message("first failure"),
                    Cmd::show_message("second failure"),
                ]),
                _ => Cmd::none(),
            },
            GadgetEvent::Msg(Msg::Done(text)) if text.starts_with("fetched") => Cmd::dismiss(),
            _ => Cmd::none(),
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(SdkRequests);
