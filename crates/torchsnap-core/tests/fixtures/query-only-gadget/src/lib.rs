// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that exports `lifecycle` and `query` and answers a search
// for `ping` with one row, so a test sees the export was called, and one
// for `echo` with a row that shows the request it was given.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:query-only/query-only",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::tree::{Node, Prop, Tree, Value};
use torchsnap::gadget::ui_types::Effect;

struct QueryOnly;

export!(QueryOnly);

impl LifecycleGuest for QueryOnly {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for QueryOnly {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let query = request.query;
        // `echo` answers with the whole request, so a test sees what the
        // host put in it.
        let (key, title) = match query.as_str() {
            "ping" => ("pong".to_owned(), "Pong".to_owned()),
            "echo" => (
                "echo".to_owned(),
                format!("echo|{}", request.matched_prefix.unwrap_or_default()),
            ),
            _ => (String::new(), String::new()),
        };
        if key.is_empty() {
            return QueryResponse {
                results: None,
                inline: None,
                wake_gadget: false,
                props: Vec::new(),
            };
        }
        let text = |name: &str, value: &str| Prop {
            name: name.to_owned(),
            value: Value::Text(value.to_owned()),
        };
        let item = Node {
            kind: "ts.item".to_owned(),
            key: Some(key),
            props: vec![
                text("title", &title),
                Prop {
                    name: "score".to_owned(),
                    value: Value::Int(50),
                },
            ],
            children: Vec::new(),
        };
        let results = Node {
            kind: "ts.results".to_owned(),
            key: None,
            props: Vec::new(),
            children: vec![1],
        };
        QueryResponse {
            results: Some(Tree {
                nodes: vec![results, item],
                props: Vec::new(),
            }),
            inline: None,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

fn execute(command: String) -> Result<Vec<Effect>, String> {
    match command.as_str() {
        "dismiss" => Ok(vec![Effect::Dismiss]),
        other => Err(format!("unknown command {other}")),
    }
}

impl GadgetEventsGuest for QueryOnly {
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
        for event in events {
            if let GadgetEvent::Action(argument) = event {
                effects.extend(execute(argument)?);
            }
        }
        Ok(GadgetUpdate {
            effects: vec![effects],
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("no stats".to_owned())
    }
}
