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

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;
use torchsnap::gadget::catalog::publish;
use torchsnap::gadget::tree::{Node, Prop, Tree, Value};
use torchsnap::gadget::ui_types::Effect;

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
        root: 0,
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
        root: 0,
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

impl SearchGuest for CatalogGadget {
    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        match query.as_str() {
            "replace" => publish(&one("replaced")),
            "clear" => publish(&results(Vec::new())),
            "refuse" => publish(&wrong_root()),
            "flood" => {
                for round in 0..100 {
                    publish(&one(&format!("flood-{round}")));
                }
            }
            "trap" => panic!("the catalog gadget traps on request"),
            _ => {}
        }
        SearchResponse {
            results: None,
            inline: None,
            props: Vec::new(),
        }
    }

    fn execute(_command: String) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }
}

impl GadgetEventsGuest for CatalogGadget {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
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

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("the catalog gadget has no stats".to_owned())
    }
}

impl SettingEventsGuest for CatalogGadget {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for CatalogGadget {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl MessagingGuest for CatalogGadget {
    fn handle_message(_method: String, _payload: String) -> Result<String, String> {
        Ok(String::new())
    }
}

impl TasksGuest for CatalogGadget {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}
