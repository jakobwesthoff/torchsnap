// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Views that send image bytes and markdown through the WIT: one image
// is over the host's limit for one image, and the markdown holds links
// the host must refuse. Its search answers an inline view of a package
// picture and a note with a link. The README says why there is no SDK
// here.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:images/images",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::ui::Guest as UiGuest;
use torchsnap::gadget::tree::{ImageBytes, Node, Prop, Tree, Value};
use torchsnap::gadget::ui_types::{Event, HostState, OpenRequest, ViewInfo, ViewUpdate};

/// One byte over the 8 MiB the host takes for one image.
const LARGE: usize = 8 * 1024 * 1024 + 1;

struct Images;

export!(Images);

impl LifecycleGuest for Images {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl GadgetEventsGuest for Images {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn update(_events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        Ok(GadgetUpdate {
            effects: Vec::new(),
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

fn text(name: &str, value: &str) -> Prop {
    Prop {
        name: name.to_owned(),
        value: Value::Text(value.to_owned()),
    }
}

/// An image node showing the bytes under `key`.
fn image(key: &str) -> Node {
    Node {
        kind: "ts.image".to_owned(),
        key: None,
        props: vec![
            text("source-kind", "key"),
            text("source", key),
            Prop {
                name: "decorative".to_owned(),
                value: Value::Flag(true),
            },
        ],
        children: Vec::new(),
    }
}

/// A stack of the two images.
fn pictures() -> Tree {
    Tree {
        root: 0,
        nodes: vec![
            Node {
                kind: "ts.stack".to_owned(),
                key: None,
                props: Vec::new(),
                children: vec![1, 2],
            },
            image("small"),
            image("large"),
        ],
        props: Vec::new(),
    }
}

/// Three links: one the host opens, one whose target the link rule
/// refuses (a user part that hides the real host), and one of a scheme
/// the gadget's opener does not grant.
const NOTES: &str = "[docs](https://example.com/docs) \
[apple](https://apple.com@evil.example/) [plain](http://example.com/plain)";

/// A stack holding the markdown under the key `md`.
fn notes() -> Tree {
    Tree {
        root: 0,
        nodes: vec![
            Node {
                kind: "ts.stack".to_owned(),
                key: None,
                props: Vec::new(),
                children: vec![1],
            },
            Node {
                kind: "ts.markdown".to_owned(),
                key: Some("md".to_owned()),
                props: vec![text("source", NOTES)],
                children: Vec::new(),
            },
        ],
        props: Vec::new(),
    }
}

/// A link the host strips in a search's inline view, which has no session
/// to open it through.
const INLINE_NOTE: &str = "See [docs](https://example.com/docs) for more";

/// An inline view of the package's `pic.png` above a note with a link.
fn inline_view() -> Tree {
    Tree {
        root: 0,
        nodes: vec![
            Node {
                kind: "ts.inline".to_owned(),
                key: Some("picture".to_owned()),
                props: vec![
                    text("title", "Picture"),
                    Prop {
                        name: "score".to_owned(),
                        value: Value::Int(500),
                    },
                ],
                children: vec![1],
            },
            Node {
                kind: "ts.stack".to_owned(),
                key: None,
                props: Vec::new(),
                children: vec![2, 3],
            },
            Node {
                kind: "ts.image".to_owned(),
                key: None,
                props: vec![
                    text("source-kind", "asset"),
                    text("source", "pic.png"),
                    text("alt", "A red picture"),
                ],
                children: Vec::new(),
            },
            Node {
                kind: "ts.markdown".to_owned(),
                key: Some("note".to_owned()),
                props: vec![text("source", INLINE_NOTE)],
                children: Vec::new(),
            },
        ],
        props: Vec::new(),
    }
}

impl SearchGuest for Images {
    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
            results: None,
            inline: Some(inline_view()),
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

fn answer(render: Option<Tree>, images: Vec<ImageBytes>) -> ViewUpdate {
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

impl UiGuest for Images {
    fn describe() -> Vec<ViewInfo> {
        ["pictures", "notes"]
            .into_iter()
            .map(|name| ViewInfo {
                name: name.to_owned(),
                title: None,
                prefix: None,
                record_frecency: false,
                props: Vec::new(),
            })
            .collect()
    }

    fn open(_session: u64, request: OpenRequest) -> Result<ViewUpdate, String> {
        if request.view == "notes" {
            return Ok(answer(Some(notes()), Vec::new()));
        }
        Ok(answer(
            Some(pictures()),
            vec![
                ImageBytes {
                    key: "small".to_owned(),
                    bytes: vec![1, 2, 3],
                },
                ImageBytes {
                    key: "large".to_owned(),
                    bytes: vec![7; LARGE],
                },
            ],
        ))
    }

    fn update(_session: u64, _events: Vec<Event>, _state: HostState) -> Result<ViewUpdate, String> {
        Ok(answer(None, Vec::new()))
    }

    fn close(_session: u64) {}
}
