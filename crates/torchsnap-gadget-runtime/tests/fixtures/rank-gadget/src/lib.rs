// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Rank gadget
//
// A search that ranks its rows with `ui::Matcher` and builds no view:
// the name-section test reads its build for the matcher it links.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

const FRUITS: [&str; 4] = ["Apple", "Banana", "Cherry", "Pineapple"];

struct RankGadget;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Copy(String),
}

impl Gadget for RankGadget {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((RankGadget, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }

    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let matcher = ui::Matcher::new(&request.query);
        let rows = matcher
            .rank(&FRUITS, |fruit| matcher.score(&[fruit]))
            .into_iter()
            .map(|hit| {
                let fruit = FRUITS[hit.index];
                ui::item(fruit, fruit)
                    .title_highlights(matcher.highlights(fruit))
                    .copy(Msg::Copy(fruit.to_owned()))
                    .scored(hit.score)
            })
            .collect();
        (QueryResponse::results(rows), Cmd::none())
    }
}

torchsnap_gadget_sdk::define_gadget!(RankGadget);
