// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Catalog Test Gadget
//
// Test-only WASM gadget that publishes its catalog through the
// `catalog` import with trees built by hand from the generated
// bindings, not through the SDK: the host is tested against what any
// component can send.
//
// - `enable` publishes one entry, the same as hello-world's.
// - `search` with the query `replace`, `clear`, `refuse`, `flood` or
//   `trap` publishes another list, an empty one, a tree with the wrong
//   root, 100 lists in a row (the last one with the entry `flood-99`),
//   or traps.
// - The setting `publish_key` publishes one entry keyed by its value.
//
// Rebuild via `just build-test-fixtures` whenever the shared WIT world
// changes.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use torchsnap::gadget::catalog::publish;
use torchsnap::gadget::tree::{Node, Prop, Tree, Value};

struct CatalogGadget;

export!(CatalogGadget);

// ---- trees ----------------------------------------------------

fn text(name: &str, value: &str) -> Prop {
    Prop {
        name: name.to_owned(),
        value: Value::Text(value.to_owned()),
    }
}

/// A `ts.item` with a key, a title and the props after them.
fn item(key: &str, title: &str, mut props: Vec<Prop>) -> Node {
    props.insert(0, text("title", title));
    Node {
        kind: "ts.item".to_owned(),
        key: Some(key.to_owned()),
        props,
        children: Vec::new(),
    }
}

/// A `ts.results` tree of `items`, in order.
fn results(items: Vec<Node>) -> Tree {
    let mut nodes = vec![Node {
        kind: "ts.results".to_owned(),
        key: None,
        props: Vec::new(),
        children: (1..=items.len() as u32).collect(),
    }];
    nodes.extend(items);
    Tree {
        nodes,
        props: Vec::new(),
    }
}

/// hello-world's catalog entry, as its SDK encodes it.
fn greeting() -> Tree {
    results(vec![item(
        "greet",
        "Say Hello",
        vec![
            text("subtitle", "Hello World WASM gadget"),
            Prop {
                name: "keywords".to_owned(),
                value: Value::Texts(vec!["hello".into(), "greet".into(), "test".into()]),
            },
            text("icon-kind", "hero-icon"),
            text("icon", "hand-raised"),
            text("action.primary.label", "Run"),
            text("action.primary.command", "\"Greet\""),
        ],
    )])
}

fn one(key: &str) -> Tree {
    results(vec![item(key, key, Vec::new())])
}

fn wrong_root() -> Tree {
    Tree {
        nodes: vec![Node {
            kind: "ts.inline".to_owned(),
            key: Some("x".to_owned()),
            props: vec![text("title", "x")],
            children: Vec::new(),
        }],
        props: Vec::new(),
    }
}

// ---- exports --------------------------------------------------

impl LifecycleGuest for CatalogGadget {
    fn enable() -> Result<(), String> {
        publish(&greeting());
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for CatalogGadget {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let query = request.query;
        match query.as_str() {
            "replace" => {
                publish(&one("replaced"));
            }
            "clear" => {
                publish(&results(Vec::new()));
            }
            "refuse" => {
                publish(&wrong_root());
            }
            "flood" => {
                for round in 0..100 {
                    publish(&one(&format!("flood-{round}")));
                }
            }
            "trap" => panic!("the catalog gadget traps on request"),
            _ => {}
        }
        QueryResponse {
            results: None,
            inline: None,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

impl GadgetEventsGuest for CatalogGadget {
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        for event in events {
            if let GadgetEvent::SettingChanged(change) = event
                && change.key == "publish_key"
            {
                // The value is JSON; a string arrives in quotes.
                publish(&one(change.value.trim_matches('"')));
            }
        }
        Ok(GadgetUpdate {
            effects: Vec::new(),
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("the catalog gadget has no stats".to_owned())
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for CatalogGadget {
    fn describe() -> Vec<torchsnap::gadget::ui_types::ViewInfo> {
        Vec::new()
    }

    fn open(
        _session: u64,
        _request: torchsnap::gadget::ui_types::OpenRequest,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Err("the fixture has no views".to_owned())
    }

    fn update(
        _session: u64,
        _events: Vec<torchsnap::gadget::ui_types::Event>,
        _state: torchsnap::gadget::ui_types::HostState,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Err("the fixture has no views".to_owned())
    }

    fn close(_session: u64, _info: torchsnap::gadget::ui_types::CloseInfo) {}
}
