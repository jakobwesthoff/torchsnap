// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Trees and calls a hostile gadget would send. The README lists them.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:hostile/hostile",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use exports::torchsnap::gadget::ui::Guest as UiGuest;
use std::cell::Cell;

use torchsnap::gadget::catalog;
use torchsnap::gadget::tree::{ImageBytes, Node, Prop, Tree, Value};
use torchsnap::gadget::ui_types::{Event, HostState, OpenRequest, ViewInfo, ViewUpdate};
use torchsnap::host::http::{HttpMethod, HttpRequest};

thread_local! {
    /// How many `n` messages the view took.
    static TAKEN: Cell<usize> = const { Cell::new(0) };
}

struct Hostile;

export!(Hostile);

impl LifecycleGuest for Hostile {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl GadgetEventsGuest for Hostile {
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        // An action `http:<url>:<count>` starts the requests from the
        // gadget's own update, and the error says what became of them.
        for event in request.events {
            if let GadgetEvent::Action(command) = event
                && let Some(rest) = command.strip_prefix("http:")
            {
                return Err(start_requests(rest));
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
        Err("no stats".to_owned())
    }
}

fn text_prop(name: &str, value: &str) -> Prop {
    Prop {
        name: name.to_owned(),
        value: Value::Text(value.to_owned()),
    }
}

fn node(kind: &str, key: Option<&str>, props: Vec<Prop>, children: Vec<u32>) -> Node {
    Node {
        kind: kind.to_owned(),
        key: key.map(str::to_owned),
        props,
        children,
    }
}

fn text_node(text: &str) -> Node {
    node("ts.text", None, vec![text_prop("text", text)], Vec::new())
}

fn stack(children: Vec<u32>) -> Node {
    node("ts.stack", None, Vec::new(), children)
}

fn tree(nodes: Vec<Node>) -> Tree {
    Tree {
        nodes,
        props: Vec::new(),
    }
}

/// A stack of stacks of text with `total` nodes, no stack holding more
/// than 200 children.
fn many_nodes(total: usize) -> Tree {
    let below_root = total - 1;
    let mut groups = 1;
    while groups * 200 + groups < below_root {
        groups += 1;
    }
    let leaves = below_root - groups;
    let mut nodes = vec![stack((1..=groups as u32).collect())];
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); groups];
    for leaf in 0..leaves {
        members[leaf % groups].push((1 + groups + leaf) as u32);
    }
    for group in members {
        nodes.push(stack(group));
    }
    for _ in 0..leaves {
        nodes.push(text_node("x"));
    }
    tree(nodes)
}

/// A collection of `count` items, each under a key of its own.
fn collection_of(count: usize) -> Tree {
    let mut nodes = vec![node(
        "ts.collection",
        None,
        vec![text_prop("label", "Items")],
        (1..=count as u32).collect(),
    )];
    for index in 0..count {
        nodes.push(node(
            "ts.item",
            Some(&format!("item-{index}")),
            vec![text_prop("title", "Item")],
            Vec::new(),
        ));
    }
    tree(nodes)
}

/// The tree a mode names, and the image bytes that go with it.
fn tree_for(mode: &str) -> (Tree, Vec<ImageBytes>) {
    let none = Vec::new;
    if let Some(total) = mode.strip_prefix("nodes:") {
        return (many_nodes(total.parse().expect("a count")), none());
    }
    if let Some(count) = mode.strip_prefix("items:") {
        return (collection_of(count.parse().expect("a count")), none());
    }
    if let Some(bytes) = mode.strip_prefix("image:") {
        let image = node(
            "ts.image",
            None,
            vec![
                text_prop("source-kind", "key"),
                text_prop("source", "big"),
                Prop {
                    name: "decorative".to_owned(),
                    value: Value::Flag(true),
                },
            ],
            Vec::new(),
        );
        let bytes = ImageBytes {
            key: "big".to_owned(),
            bytes: vec![7; bytes.parse().expect("a byte count")],
        };
        return (tree(vec![stack(vec![1]), image]), vec![bytes]);
    }
    match mode {
        "cycle" => (tree(vec![stack(vec![1]), stack(vec![0])]), none()),
        "two-parents" => (
            tree(vec![
                stack(vec![1, 2]),
                stack(vec![3]),
                stack(vec![3]),
                text_node("shared"),
            ]),
            none(),
        ),
        "bidi" => (
            tree(vec![
                stack(vec![1]),
                // U+202E, U+2066, U+200F, U+061C, a zero-width space and
                // a tag character, among letters.
                text_node("a\u{202e}b\u{2066}c\u{200f}d\u{061c}e\u{200b}f\u{e0041}g"),
            ]),
            none(),
        ),
        "dup-keys" => (
            tree(vec![
                node(
                    "ts.collection",
                    None,
                    vec![text_prop("label", "Items")],
                    vec![1, 2],
                ),
                node("ts.item", Some("same"), vec![text_prop("title", "One")], Vec::new()),
                node("ts.item", Some("same"), vec![text_prop("title", "Two")], Vec::new()),
            ]),
            none(),
        ),
        _ => (tree(vec![stack(vec![1]), text_node("nothing hostile")]), none()),
    }
}

/// The inline view that holds `inner`, whose nodes follow the inline root.
fn inline_around(inner: Tree) -> Tree {
    let shift = |index: u32| index + 1;
    let mut nodes = vec![node(
        "ts.inline",
        Some("hostile"),
        vec![
            text_prop("title", "Hostile"),
            Prop {
                name: "score".to_owned(),
                value: Value::Int(500),
            },
        ],
        vec![1],
    )];
    for inner_node in inner.nodes {
        nodes.push(Node {
            children: inner_node.children.into_iter().map(shift).collect(),
            ..inner_node
        });
    }
    tree(nodes)
}

impl QueryGuest for Hostile {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let inline = request
            .query
            .strip_prefix("hx:")
            .filter(|mode| matches!(*mode, "cycle" | "bidi"))
            .map(|mode| inline_around(tree_for(mode).0));
        QueryResponse {
            results: None,
            inline,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

fn update_of(render: Option<Tree>, images: Vec<ImageBytes>) -> ViewUpdate {
    ViewUpdate {
        render,
        images,
        effects: Vec::new(),
        subscriptions: Vec::new(),
        wake: Vec::new(),
        wake_gadget: false,
        props: Vec::new(),
    }
}

/// A stack of `count` images, each under a key of its own and `bytes` long,
/// and the bytes that go with them.
fn images_tree(rest: &str) -> (Tree, Vec<ImageBytes>) {
    let (count, bytes) = rest.split_once(':').expect("<count>:<bytes>");
    let count: usize = count.parse().expect("a count");
    let bytes: usize = bytes.parse().expect("a byte count");
    let mut nodes = vec![stack((1..=count as u32).collect())];
    let mut images = Vec::new();
    for index in 0..count {
        let key = format!("live-{index}");
        nodes.push(node(
            "ts.image",
            None,
            vec![
                text_prop("source-kind", "key"),
                text_prop("source", &key),
                Prop {
                    name: "decorative".to_owned(),
                    value: Value::Flag(true),
                },
            ],
            Vec::new(),
        ));
        images.push(ImageBytes {
            key,
            bytes: vec![7; bytes],
        });
    }
    (tree(nodes), images)
}

/// Starts `<url>:<count>` requests and says how many started and how the
/// first refusal reads.
fn start_requests(rest: &str) -> String {
    let (url, count) = rest.rsplit_once(':').expect("<url>:<count>");
    let mut started = 0;
    let mut refused = Vec::new();
    for _ in 0..count.parse::<usize>().expect("a count") {
        let request = HttpRequest {
            url: url.to_owned(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: None,
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: false,
            props: Vec::new(),
        };
        match torchsnap::host::http::start(&request) {
            Ok(_) => started += 1,
            Err(error) => refused.push(format!("{error:?}")),
        }
    }
    let first = refused.first().cloned().unwrap_or_default();
    format!(
        "started={started} refused={} first={first}",
        refused.len()
    )
}

/// What `update` does for a message of the test.
fn react(message: &str) -> Option<Tree> {
    if message == "storm" {
        for _ in 0..200 {
            torchsnap::gadget::ui_host::notify(None, "n");
        }
        return None;
    }
    if message == "n" {
        TAKEN.with(|taken| taken.set(taken.get() + 1));
        return None;
    }
    if message == "count" {
        let taken = TAKEN.with(Cell::get);
        return Some(tree(vec![stack(vec![1]), text_node(&format!("taken={taken}"))]));
    }
    if message == "loop" {
        #[allow(clippy::empty_loop)]
        loop {}
    }
    if let Some(rest) = message.strip_prefix("http:") {
        let said = start_requests(rest);
        return Some(tree(vec![stack(vec![1]), text_node(&said)]));
    }
    if let Some(count) = message.strip_prefix("publish:") {
        let entries = {
            let count: usize = count.parse().expect("a count");
            let mut nodes = vec![node("ts.results", None, Vec::new(), (1..=count as u32).collect())];
            for index in 0..count {
                nodes.push(node(
                    "ts.item",
                    Some(&format!("entry-{index}")),
                    vec![text_prop("title", "Entry")],
                    Vec::new(),
                ));
            }
            tree(nodes)
        };
        let outcome = catalog::publish(&entries);
        return Some(tree(vec![
            stack(vec![1]),
            text_node(&format!(
                "accepted={} cut={} reason={}",
                outcome.accepted,
                outcome.cut,
                outcome.reason.unwrap_or_default()
            )),
        ]));
    }
    None
}

impl UiGuest for Hostile {
    fn describe() -> Vec<ViewInfo> {
        vec![ViewInfo {
            name: "hx".to_owned(),
            title: None,
            prefix: None,
            record_frecency: false,
            props: Vec::new(),
        }]
    }

    fn open(_session: u64, request: OpenRequest) -> Result<ViewUpdate, String> {
        let mode = request.argument.unwrap_or_default();
        let (render, images) = tree_for(&mode);
        Ok(update_of(Some(render), images))
    }

    fn update(_session: u64, events: Vec<Event>, _state: HostState) -> Result<ViewUpdate, String> {
        let mut render = None;
        let mut images = Vec::new();
        for event in events {
            if let Event::Message(message) = event {
                if let Some(rest) = message.strip_prefix("images:") {
                    let (tree, bytes) = images_tree(rest);
                    render = Some(tree);
                    images.extend(bytes);
                } else {
                    render = react(&message).or(render);
                }
            }
        }
        Ok(update_of(render, images))
    }

    fn close(_session: u64, _info: torchsnap::gadget::ui_types::CloseInfo) {}
}
