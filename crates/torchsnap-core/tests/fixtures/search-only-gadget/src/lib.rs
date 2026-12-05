// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that exports `lifecycle` and `search` and answers a search
// for `ping` with one row, so a test sees the export was called.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:search-only/search-only",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::search::{CatalogEntry, Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use torchsnap::gadget::tree::{Node, Prop, Tree, Value};
use torchsnap::gadget::ui_types::Effect;

struct SearchOnly;

export!(SearchOnly);

impl LifecycleGuest for SearchOnly {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SearchGuest for SearchOnly {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        if query != "ping" {
            return SearchResponse {
                results: None,
                inline: None,
                props: Vec::new(),
            };
        }
        let text = |name: &str, value: &str| Prop {
            name: name.to_owned(),
            value: Value::Text(value.to_owned()),
        };
        let item = Node {
            kind: "ts.item".to_owned(),
            key: Some("pong".to_owned()),
            props: vec![
                text("title", "Pong"),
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
        SearchResponse {
            results: Some(Tree {
                root: 0,
                nodes: vec![results, item],
                props: Vec::new(),
            }),
            inline: None,
            props: Vec::new(),
        }
    }

    fn execute(command: String) -> Result<Vec<Effect>, String> {
        match command.as_str() {
            "dismiss" => Ok(vec![Effect::Dismiss]),
            other => Err(format!("unknown command {other}")),
        }
    }
}

impl GadgetEventsGuest for SearchOnly {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    // The case runs the code of the interface it belongs to.
    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        let mut effects = Vec::new();
        for event in events {
            if let GadgetEvent::Action(argument) = event {
                effects.extend(<SearchOnly as SearchGuest>::execute(argument)?);
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("no stats".to_owned())
    }
}
