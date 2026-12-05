// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Bad prefix gadget
//
// `start` begins a task that sleeps an hour, so a request is open
// when the host checks what the gadget describes. The prefix `bad`
// starts and ends with a letter, which the host refuses, and the
// start fails after the request began.
// =========================================================

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Slept,
}

struct BadPrefix;

impl Gadget for BadPrefix {
    type Msg = Msg;

    const PREFIXES: &'static [&'static str] = &["bad"];

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((
            Self,
            Cmd::task("sleep", async {
                let _ = time::sleep(Duration::from_secs(3600)).await;
                Msg::Slept
            }),
        ))
    }
}

torchsnap_gadget_sdk::define_gadget!(BadPrefix);
