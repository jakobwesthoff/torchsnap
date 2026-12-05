// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Collection plain gadget
//
// The list of `collection-gadget` without `ui::filter_list`: the gadget
// filters nothing, so its build must link none of the matcher. The
// name-section test reads it.
// =========================================================

use serde::{Deserialize, Serialize};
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

    fn view(&self) -> ui::Primitive<LettersMsg> {
        let rows: Vec<_> = self
            .letters
            .iter()
            .map(|letter| {
                ui::list_entry(ui::ListEntry {
                    actions: Actions::new().copy(Action::new(LettersMsg::Copy(letter.clone()))),
                    ..ui::ListEntry::new(letter.as_str(), letter.as_str())
                })
            })
            .collect();
        ui::list(
            "letters",
            "Letters",
            ui::EntrySize::Single,
            rows,
            Vec::new(),
        )
    }
}

torchsnap_gadget_sdk::define_gadget!(CollectionGadget, views: [Letters]);
