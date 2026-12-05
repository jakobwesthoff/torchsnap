// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Loop at enable
//
// `start` computes forever. The host's time limit or a cut by the
// host is the only way out.
// =========================================================

use std::hint::black_box;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Never,
}

struct LoopAtEnable;

impl Gadget for LoopAtEnable {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        loop {
            black_box(0u64);
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(LoopAtEnable);
