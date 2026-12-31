// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Views gadget
//
// A gadget with views for the host's tests of view sessions. Each view
// exercises one path; the README lists them. The gadget's search prefix
// `vs ` answers no rows, so a test can tell a query routed to `search`
// from one routed to a view.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

struct ViewsGadget {
    notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Add(String),
}

impl Gadget for ViewsGadget {
    type Msg = Msg;

    const PREFIXES: &'static [&'static str] = &["vs "];

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((
            ViewsGadget {
                notes: vec!["milk".into(), "bread".into()],
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        if let GadgetEvent::Msg(Msg::Add(note)) = event {
            self.notes.push(note);
        }
        Cmd::none()
    }

    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        (QueryResponse::results(Vec::new()), Cmd::none())
    }
}

// ---- list -----------------------------------------------------

/// The notes that contain the query.
struct ListView {
    query: String,
    notes: Vec<String>,
    /// A row `ran <note>` for each `Run`, so a test sees in the next tree
    /// that the action reached the view.
    ran: Vec<String>,
    /// Set by `StickOnClose`: the view's `close` then never returns.
    stuck_on_close: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum ListMsg {
    Copy(String),
    /// Adds a row for the note to the list.
    Run(String),
    /// Panics in the view's update, which traps the guest call.
    Panic,
    /// Loops in the view's update until the host cuts the call.
    Spin,
    /// Makes the view's `close` loop until the host cuts the call.
    StickOnClose,
}

impl View for ListView {
    const NAME: &'static str = "list";
    const TITLE: Option<&'static str> = Some("Notes");
    const PREFIX: Option<&'static str> = Some("v ");
    const RECORD_FRECENCY: bool = true;
    type Context = ViewsGadget;
    type Msg = ListMsg;

    fn open(gadget: &ViewsGadget, request: OpenRequest) -> Result<(Self, Cmd<ListMsg>), String> {
        Ok((
            ListView {
                query: request.query,
                notes: gadget.notes.clone(),
                ran: Vec::new(),
                stuck_on_close: false,
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _gadget: &ViewsGadget, event: Event<ListMsg>) -> Cmd<ListMsg> {
        match event {
            Event::Query(query) => {
                self.query = query;
                Cmd::none()
            }
            Event::Msg(ListMsg::Copy(_)) => Cmd::dismiss(),
            Event::Msg(ListMsg::Run(note)) => {
                self.ran.push(format!("ran {note}"));
                Cmd::none()
            }
            Event::Msg(ListMsg::Panic) => panic!("the list view panics on purpose"),
            Event::Msg(ListMsg::Spin) => loop {
                std::hint::black_box(());
            },
            Event::Msg(ListMsg::StickOnClose) => {
                self.stuck_on_close = true;
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn close(self, _gadget: &ViewsGadget) {
        while self.stuck_on_close {
            std::hint::black_box(());
        }
    }

    fn view(&self) -> ui::Primitive<ListMsg> {
        let rows: Vec<ui::Primitive<ListMsg>> = self
            .notes
            .iter()
            .chain(&self.ran)
            .filter(|note| note.contains(&self.query))
            .map(|note| {
                ui::list_entry(ui::ListEntry {
                    actions: Actions::new()
                        .primary("Run", ListMsg::Run(note.clone()))
                        .copy(Action::new(ListMsg::Copy(note.clone()))),
                    ..ui::ListEntry::new(note.as_str(), note.as_str())
                })
            })
            .collect();
        if rows.is_empty() {
            return ui::empty_state(ui::EmptyState::new("No notes"));
        }
        ui::list(ui::List::new("notes", "Notes", rows))
    }
}

// ---- plain ----------------------------------------------------

/// A view without a prefix.
struct PlainView;

impl View for PlainView {
    const NAME: &'static str = "plain";
    type Context = ViewsGadget;
    type Msg = ListMsg;

    fn open(_gadget: &ViewsGadget, _request: OpenRequest) -> Result<(Self, Cmd<ListMsg>), String> {
        Ok((PlainView, Cmd::none()))
    }

    fn update(&mut self, _gadget: &ViewsGadget, _event: Event<ListMsg>) -> Cmd<ListMsg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<ListMsg> {
        ui::Primitive::from(ui::primitives::TextProps {
            text: ui::Block::sanitized("plain"),
            ..Default::default()
        })
    }
}

torchsnap_gadget_sdk::define_gadget!(ViewsGadget, views: [ListView, PlainView]);
