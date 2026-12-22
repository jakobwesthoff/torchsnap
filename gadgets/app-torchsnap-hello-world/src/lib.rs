// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Hello World Gadget
//
// Validates the end-to-end WASM gadget pipeline with the
// catalog, a query and a view:
//
// - Catalog: returns a single "Say Hello" entry
// - Query:   generates 50,000 petname entries when it starts
//            and ranks them with the launcher's matcher
// - View:    `!` opens the echo view, which shows what is typed
//            after it, copies it and fetches https://example.com
//            in a task to show its status and size
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{ActionableProps, TabgroupProps, TextProps};
use torchsnap_gadget_sdk::ui::tokens::TextSize;

mod petnames;

/// The corpus is generated once, when the gadget starts, and searched on
/// every keystroke without a prefix.
struct HelloWorld {
    petnames: Vec<String>,
}

define_gadget!(HelloWorld, views: [EchoView]);

/// What the gadget's actions do.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    /// The "Say Hello" catalog entry: log a greeting.
    Greet,
    /// Copy a petname to the clipboard.
    CopyName(String),
}

impl Gadget for HelloWorld {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let op = logging::op("Generated petnames");
        let petnames = petnames::generate_petnames(50_000);
        op.field("count", petnames.len()).finish();
        Ok((HelloWorld { petnames }, Cmd::none()))
    }

    fn stop(self) {
        info!("Hello World gadget disabled");
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::Greet) => {
                info!("Hello from the WASM gadget");
                Cmd::dismiss()
            }
            GadgetEvent::Msg(Command::CopyName(name)) => match clipboard::write_text(&name) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy to clipboard: {error}")),
            },
            _ => Cmd::none(),
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let matched_prefix = request.matched_prefix.as_deref();
        // `!` belongs to the echo view, so `query` only ever runs
        // without a prefix.
        if query.is_empty() || matched_prefix.is_some() {
            return (QueryResponse::nothing(), Cmd::none());
        }

        // Without a prefix, fuzzy-search the petname corpus.
        let results = petnames::fuzzy_search(query, &self.petnames);
        trace!(query = query, count = results.len(); "fuzzy search over the petnames");

        let response = if results.is_empty() {
            QueryResponse::nothing()
        } else {
            QueryResponse::results(results)
        };
        (response, Cmd::none())
    }

    fn catalog(&self) -> Vec<ui::Item<Command>> {
        vec![
            ui::item("greet", "Say Hello")
                .subtitle("Hello World WASM gadget")
                .icon(Icon::HeroIcon("hand-raised".into()))
                .keywords(["hello", "greet", "test"])
                .primary("Run", Command::Greet),
        ]
    }
}

// =========================================================
// The echo view, behind `!`
// =========================================================

/// The one page the echo view fetches.
const FETCHED_URL: &str = "https://example.com/";

/// Shows what is typed after `!`, copies it, and fetches a page in a task.
struct EchoView {
    query: String,
    /// What the status line says about the fetch, `None` before one ran.
    fetch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum EchoMsg {
    Copy(String),
    Fetch,
    Fetched(String),
}

/// What the status line says of the fetch's outcome.
async fn fetch_example() -> String {
    match http::fetch(http::Request::get(FETCHED_URL)).await {
        Ok(response) => format!("{}, {} bytes", response.status, response.body.len()),
        Err(error) => format!("Could not fetch: {error}"),
    }
}

impl View for EchoView {
    const NAME: &'static str = "echo";
    const PREFIX: Option<&'static str> = Some("!");

    type Context = HelloWorld;
    type Msg = EchoMsg;

    fn open(_: &HelloWorld, request: OpenRequest) -> Result<(Self, Cmd<EchoMsg>), String> {
        Ok((
            EchoView {
                query: request.query,
                fetch: None,
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _: &HelloWorld, event: Event<EchoMsg>) -> Cmd<EchoMsg> {
        match event {
            Event::Query(query) => {
                self.query = query;
                Cmd::none()
            }
            Event::Msg(EchoMsg::Copy(text)) => match clipboard::write_text(&text) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy to clipboard: {error}")),
            },
            // A second fetch under the same key replaces the first.
            Event::Msg(EchoMsg::Fetch) => {
                self.fetch = Some("Loading".into());
                Cmd::task("fetch", async { EchoMsg::Fetched(fetch_example().await) })
            }
            Event::Msg(EchoMsg::Fetched(status)) => {
                self.fetch = Some(status);
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<EchoMsg> {
        let greeting = ui::column(ui::Column {
            padding: ui::Edges {
                top: 12.0,
                right: 16.0,
                bottom: 12.0,
                left: 16.0,
            },
            ..ui::Column::new(vec![text("Hello from WASM gadget!", TextSize::Lg)])
        });
        let typed = self.query.trim();
        // Until something is typed the echo says what to do and has
        // nothing to copy, so it is no stop.
        let echo = if typed.is_empty() {
            ui::card(text("Type something after !", TextSize::Base))
        } else {
            let card = ui::Primitive::from(ActionableProps {
                key: "echo".into(),
                label: typed.into(),
                actions: Actions::new()
                    .primary("Copy", EchoMsg::Copy(typed.to_owned()))
                    .secondary("Fetch", EchoMsg::Fetch),
                disabled: false,
                query_preview: None,
                child: ui::card(text(typed, TextSize::Base)),
            });
            // A lone actionable never takes the search field's Return, the
            // tabgroup around it does, so Enter copies.
            ui::Primitive::from(TabgroupProps {
                key: "echo-stop".into(),
                active: true,
                initial: None,
                child: card,
            })
        };
        let mut parts = vec![greeting, echo];
        if let Some(status) = &self.fetch {
            // The status line has no inset of its own. A launcher view
            // draws straight into the card, so the view pads the line.
            parts.push(ui::column(ui::Column {
                padding: ui::Edges {
                    top: 0.0,
                    right: 16.0,
                    bottom: 0.0,
                    left: 16.0,
                },
                ..ui::Column::new(vec![ui::status_line(ui::Line::sanitized(status))])
            }));
        }
        ui::column(ui::Column::new(parts))
    }
}

/// A text the kit has no component for: the greeting and the echo.
fn text(content: &str, size: TextSize) -> ui::Primitive<EchoMsg> {
    ui::Primitive::from(TextProps {
        text: ui::Block::sanitized(content),
        size,
        ..TextProps::default()
    })
}

#[cfg(test)]
mod tests;
