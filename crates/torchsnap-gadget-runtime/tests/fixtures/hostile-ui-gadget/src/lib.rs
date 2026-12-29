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
use torchsnap::gadget::tree::{ImageBytes, Tree};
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
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("no stats".to_owned())
    }
}

/// A text, as the JSON of a tree.
fn text_node(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!(r#"{{"text":{{"text":"{text}"}}}}"#)
}

/// A `div` of `children`, each already the JSON of a node.
fn div(children: &[String]) -> String {
    format!(r#"{{"div":{{"children":[{}]}}}}"#, children.join(","))
}

/// A `div` of `div`s of text with `total` nodes, no `div` holding more
/// than 200 children.
fn many_nodes(total: usize) -> Tree {
    let below_root = total - 1;
    let mut groups = 1;
    while groups * 200 + groups < below_root {
        groups += 1;
    }
    let leaves = below_root - groups;
    let mut members: Vec<Vec<String>> = vec![Vec::new(); groups];
    for leaf in 0..leaves {
        members[leaf % groups].push(text_node("x"));
    }
    let divs: Vec<String> = members.iter().map(|group| div(group)).collect();
    div(&divs)
}

/// A row of a list: an actionable keyed `key` around the text `title`.
fn row(key: &str, title: &str) -> String {
    format!(
        r#"{{"actionable":{{"key":"{key}","label":"{title}","child":{}}}}}"#,
        text_node(title)
    )
}

/// `count` rows as an application list has them: an id that is a path, a
/// title, a subtitle, an icon, keywords and two actions whose commands name
/// the path. A query answer's rows carry `score`, a catalog's none.
fn ordinary_rows(count: usize, score: Option<u32>) -> Tree {
    let score = score.map_or_else(String::new, |score| format!(r#","score":{score}"#));
    let rows: Vec<String> = (0..count)
        .map(|index| {
            let path = format!("/usr/share/applications/org.example.Application{index}.desktop");
            format!(
                r#"{{"item":{{"key":"{path}","title":"Example Application {index}","subtitle":"{path}","icon":{{"hero":"rocket-launch"}},"keywords":["example","application","org.example.application{index}"],"actions":{{"primary":{{"label":"Open","command":"{{\"Open\":\"{path}\"}}"}},"secondary":{{"label":"Reveal in Files","command":"{{\"Reveal\":\"{path}\"}}"}}}}}}{score}}}"#
            )
        })
        .collect();
    format!(r#"{{"items":[{}]}}"#, rows.join(","))
}

/// A list of `count` rows, each under a key of its own.
fn collection_of(count: usize) -> Tree {
    let rows: Vec<String> = (0..count)
        .map(|index| row(&format!("item-{index}"), "Item"))
        .collect();
    collection_json(&rows)
}

/// A list keyed `items` that holds all its rows, which are the JSON of
/// nodes.
fn collection_json(rows: &[String]) -> Tree {
    format!(
        r#"{{"virtual_list":{{"key":"items","label":"Items","row_height":20.0,"total":{},"rows":[{}],"placeholder":{}}}}}"#,
        rows.len(),
        rows.join(","),
        text_node("")
    )
}

/// A decorative image of the bytes sent under `key`.
fn image_node(key: &str) -> String {
    format!(r#"{{"image":{{"source":{{"key":"{key}"}},"alt":"decorative"}}}}"#)
}

/// A `div` `depth` levels deep: nested past what the host reads.
fn deep(depth: usize) -> Tree {
    let mut node = text_node("bottom");
    for _ in 0..depth {
        node = div(&[node]);
    }
    node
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
        let bytes = ImageBytes {
            key: "big".to_owned(),
            bytes: vec![7; bytes.parse().expect("a byte count")],
        };
        return (div(&[image_node("big")]), vec![bytes]);
    }
    match mode {
        "deep" => (deep(200), none()),
        // U+202E, U+2066, U+200F, U+061C, a zero-width space and a tag
        // character, among letters.
        "bidi" => (
            div(&[text_node("a\u{202e}b\u{2066}c\u{200f}d\u{061c}e\u{200b}f\u{e0041}g")]),
            none(),
        ),
        "dup-keys" => (
            collection_json(&[row("same", "One"), row("same", "Two")]),
            none(),
        ),
        _ => (div(&[text_node("nothing hostile")]), none()),
    }
}

/// The inline view that holds `inner`.
fn inline_around(inner: Tree) -> Tree {
    format!(r#"{{"key":"hostile","title":"Hostile","score":500,"content":{inner}}}"#)
}

impl QueryGuest for Hostile {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let inline = request
            .query
            .strip_prefix("hx:")
            .filter(|mode| matches!(*mode, "deep" | "bidi"))
            .map(|mode| inline_around(tree_for(mode).0));
        let results = request
            .query
            .strip_prefix("hx:rows:")
            .map(|count| ordinary_rows(count.parse().expect("a count"), Some(500)));
        QueryResponse {
            results,
            inline,
            wake_gadget: false,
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
    }
}

/// A `div` of `count` images, each under a key of its own and `bytes` long,
/// and the bytes that go with them.
fn images_tree(rest: &str) -> (Tree, Vec<ImageBytes>) {
    let (count, bytes) = rest.split_once(':').expect("<count>:<bytes>");
    let count: usize = count.parse().expect("a count");
    let bytes: usize = bytes.parse().expect("a byte count");
    let mut nodes = Vec::new();
    let mut images = Vec::new();
    for index in 0..count {
        let key = format!("live-{index}");
        nodes.push(image_node(&key));
        images.push(ImageBytes {
            key,
            bytes: vec![7; bytes],
        });
    }
    (div(&nodes), images)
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
        return Some(div(&[text_node(&format!("taken={taken}"))]));
    }
    if message == "loop" {
        #[allow(clippy::empty_loop)]
        loop {}
    }
    if let Some(rest) = message.strip_prefix("http:") {
        let said = start_requests(rest);
        return Some(div(&[text_node(&said)]));
    }
    if let Some(count) = message.strip_prefix("publish-ordinary:") {
        let outcome = catalog::publish(&ordinary_rows(count.parse().expect("a count"), None));
        return Some(div(&[text_node(&format!(
            "accepted={} reason={}",
            outcome.accepted,
            outcome.reason.unwrap_or_default()
        ))]));
    }
    if let Some(count) = message.strip_prefix("publish:") {
        let entries = {
            let count: usize = count.parse().expect("a count");
            let rows: Vec<String> = (0..count)
                .map(|index| format!(r#"{{"item":{{"key":"entry-{index}","title":"Entry"}}}}"#))
                .collect();
            format!(r#"{{"items":[{}]}}"#, rows.join(","))
        };
        let outcome = catalog::publish(&entries);
        return Some(div(&[text_node(&format!(
            "accepted={} reason={}",
            outcome.accepted,
            outcome.reason.unwrap_or_default()
        ))]));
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

    fn close(_session: u64) {}
}
