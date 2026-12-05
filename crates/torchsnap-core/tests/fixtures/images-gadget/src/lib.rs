// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A view that sends image bytes through the WIT, one of them over the
// host's limit for one image. The README says why there is no SDK here.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:images/images",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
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
        vec![ViewInfo {
            name: "pictures".to_owned(),
            prefix: None,
            record_frecency: false,
            props: Vec::new(),
        }]
    }

    fn open(_session: u64, _request: OpenRequest) -> Result<ViewUpdate, String> {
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
