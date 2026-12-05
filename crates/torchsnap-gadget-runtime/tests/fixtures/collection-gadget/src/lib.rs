// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Collection gadget
//
// One view of 10 000 letters that the matcher filters by the query. The
// host's tests read its windows; the name-section test reads its build,
// which carries the matcher because the list asks for it.
// `collection-plain-gadget` is the same list without the matcher.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::model;
use torchsnap_gadget_sdk::prelude::*;

struct CollectionGadget;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {}

impl Gadget for CollectionGadget {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((CollectionGadget, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }
}

struct Letters {
    letters: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum LettersMsg {
    Copy(String),
}

impl View for Letters {
    const NAME: &'static str = "letters";
    const PREFIX: Option<&'static str> = Some("l ");
    type Context = CollectionGadget;
    type Msg = LettersMsg;

    fn open(
        _gadget: &CollectionGadget,
        _request: OpenRequest,
    ) -> Result<(Self, Cmd<LettersMsg>), String> {
        Ok((
            Letters {
                letters: (0..10_000).map(|n| format!("letter {n}")).collect(),
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _gadget: &CollectionGadget, event: Event<LettersMsg>) -> Cmd<LettersMsg> {
        match event {
            Event::Msg(LettersMsg::Copy(_)) => Cmd::dismiss(),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<LettersMsg> {
        ui::list("Letters")
            .filter_matcher()
            .items(
                &self.letters,
                |letter| letter.as_str(),
                |letter| {
                    ui::item(letter.as_str(), letter.as_str())
                        .copy(LettersMsg::Copy(letter.clone()))
                },
            )
            .into()
    }
}

torchsnap_gadget_sdk::define_gadget!(CollectionGadget, views: [Letters]);
