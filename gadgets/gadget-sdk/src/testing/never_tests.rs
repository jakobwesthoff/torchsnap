// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget whose rows run nothing, so its message type is `Never`
//! (architecture 12.3), wires up and runs like any other.

use torchsnap_gadget_ui::{Cmd, Never, QueryResponse, ui};

use crate::testing;
use crate::{Gadget, GadgetEvent, QueryRequest, StartContext};

/// Shows one row that only names what it found.
struct Quiet;

impl Gadget for Quiet {
    type Msg = Never;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Never>), String> {
        Ok((Quiet, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Never>) -> Cmd<Never> {
        Cmd::none()
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Never>, Cmd<Never>) {
        let query = request.query.as_str();
        let row = ui::item("found", format!("Found {query}")).scored(10);
        (QueryResponse::results(vec![row]), Cmd::none())
    }
}

/// Answers every action with a line, an extension nobody knows and another
/// line.
struct Pair;

impl Gadget for Pair {
    type Msg = u8;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<u8>), String> {
        Ok((Pair, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<u8>) -> Cmd<u8> {
        match event {
            GadgetEvent::Msg(_) => Cmd::batch([
                Cmd::from_effects(vec![
                    torchsnap_gadget_ui::Effect::ShowMessage("first".into()),
                    torchsnap_gadget_ui::Effect::Extension {
                        kind: "later".into(),
                        args: Vec::new(),
                    },
                ]),
                Cmd::show_message("kept"),
            ]),
            _ => Cmd::none(),
        }
    }
}

#[test]
fn the_harness_drops_an_extension_alone_as_the_host_does_and_says_so() {
    let mut pair = testing::start::<Pair>().expect("starts");
    let cmd = testing::update(&mut pair, GadgetEvent::Msg(1));
    assert_eq!(
        cmd.effects(),
        [
            torchsnap_gadget_ui::Effect::ShowMessage("first".into()),
            torchsnap_gadget_ui::Effect::ShowMessage("kept".into()),
        ]
    );
    let warned: Vec<String> = testing::Fakes::current()
        .take_logs()
        .into_iter()
        .map(|record| record.message)
        .collect();
    assert!(
        warned.iter().any(|line| line.contains("later")),
        "{warned:?}"
    );
}

// The export glue a WASM gadget gets from `define_gadget!`.
crate::wire_gadget!(QuietWiring for Quiet);
crate::wire_gadget!(PairWiring for Pair);

#[test]
fn a_gadget_whose_messages_are_never_sent_runs_its_search() {
    let quiet = testing::start::<Quiet>().expect("starts");
    let (response, _) = testing::query(&quiet, "tea");
    assert_eq!(response.rows()[0].item.title_text(), "Found tea");
}
