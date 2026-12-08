// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Collection gadget
//
// One view of 10 000 letters that the matcher filters by the query. The
// host's tests read its excerpts; the name-section test reads its build,
// which carries the matcher because the view ranks with `ui::Matcher`.
// `collection-plain-gadget` is the same list without the matcher.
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
    /// The letters the query keeps, by their index in `letters`, best
    /// match first.
    shown: Vec<usize>,
}

impl Letters {
    fn filter(&mut self, query: &str) {
        let matcher = ui::Matcher::new(query);
        self.shown = matcher
            .rank(&self.letters, |letter| matcher.score(&[letter]))
            .into_iter()
            .map(|hit| hit.index)
            .collect();
    }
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
        request: OpenRequest,
    ) -> Result<(Self, Cmd<LettersMsg>), String> {
        let mut letters = Letters {
            letters: (0..10_000).map(|n| format!("letter {n}")).collect(),
            shown: Vec::new(),
        };
        letters.filter(&request.query);
        Ok((letters, Cmd::none()))
    }

    fn update(&mut self, _gadget: &CollectionGadget, event: Event<LettersMsg>) -> Cmd<LettersMsg> {
        match event {
            Event::Query(query) => {
                self.filter(&query);
                Cmd::none()
            }
            Event::Msg(LettersMsg::Copy(_)) => Cmd::dismiss(),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<LettersMsg> {
        let rows: Vec<_> = self
            .shown
            .iter()
            .map(|&index| {
                let letter = &self.letters[index];
                ui::list_entry(ui::ListEntry {
                    actions: Actions::new().copy(Action::new(LettersMsg::Copy(letter.clone()))),
                    ..ui::ListEntry::new(letter.as_str(), letter.as_str())
                })
            })
            .collect();
        ui::list(ui::List::new("letters", "Letters", rows))
    }
}

torchsnap_gadget_sdk::define_gadget!(CollectionGadget, views: [Letters]);
