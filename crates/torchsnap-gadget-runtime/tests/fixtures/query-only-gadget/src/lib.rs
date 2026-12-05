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
use torchsnap::gadget::tree::Tree;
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
        QueryResponse {
            results: Some(format!(
                r#"{{"items":[{{"score":50,"item":{{"key":"{key}","title":"{title}"}}}}]}}"#
            )),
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

    // Each item answers a tree the host has to judge: `facts` is a valid
    // one, `many` holds more facts than the host keeps, `times` has a
    // date-time and a date fact, and `stack` has a root that is no facts
    // node.
    fn stats(request: StatsRequest) -> Result<Tree, String> {
        // A facts node: each fact a label and a value, a text or a time
        // by its kind.
        let facts = |labels: Vec<String>, values: Vec<String>, kinds: Vec<String>| -> Tree {
            let lines: Vec<String> = labels
                .iter()
                .zip(&values)
                .enumerate()
                .map(|(position, (label, value))| {
                    let value = match kinds.get(position).map(String::as_str) {
                        Some(style @ ("date-time" | "date" | "relative")) => format!(
                            r#"{{"time":{{"unix-seconds":{value},"style":"{style}"}}}}"#
                        ),
                        _ => format!(r#"{{"text":"{value}"}}"#),
                    };
                    format!(r#"{{"label":"{label}","value":{value}}}"#)
                })
                .collect();
            format!(
                r#"{{"kind":{{"ts.facts":{{"facts":[{}]}}}}}}"#,
                lines.join(",")
            )
        };
        match request.item.as_str() {
            "facts" => Ok(facts(
                vec!["Count".to_owned()],
                vec!["3".to_owned()],
                Vec::new(),
            )),
            "many" => Ok(facts(
                (0..70).map(|n| format!("row {n}")).collect(),
                (0..70).map(|n| n.to_string()).collect(),
                Vec::new(),
            )),
            "times" => Ok(facts(
                vec!["Stamp".to_owned(), "Day".to_owned()],
                vec!["1704164645".to_owned(), "1704164645".to_owned()],
                vec!["date-time".to_owned(), "date".to_owned()],
            )),
            "stack" => Ok(r#"{"kind":{"ts.stack":{}}}"#.to_owned()),
            other => Err(format!("no stats for {other}")),
        }
    }
}
