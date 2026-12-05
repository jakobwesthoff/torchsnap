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

use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use exports::torchsnap::gadget::ui::Guest as UiGuest;
use torchsnap::gadget::tree::{ImageBytes, Tree};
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
    fn update(_request: UpdateRequest) -> Result<GadgetUpdate, String> {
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

/// An image showing the bytes under `key`.
fn image(key: &str) -> String {
    format!(r#"{{"image":{{"source":{{"key":"{key}"}},"alt":"decorative"}}}}"#)
}

/// A `div` of the two images.
fn pictures() -> Tree {
    format!(
        r#"{{"div":{{"children":[{},{}]}}}}"#,
        image("small"),
        image("large")
    )
}

/// Three links: one the host opens, one whose target the link rule
/// refuses (a user part that hides the real host), and one of a scheme
/// the gadget's opener does not grant.
const NOTES: &str = "[docs](https://example.com/docs) \
[apple](https://apple.com@evil.example/) [plain](http://example.com/plain)";

/// A `div` holding the markdown in a `div` keyed `md`, so the markdown's
/// path is `/#0/md/#0`.
fn notes() -> Tree {
    format!(
        r#"{{"div":{{"children":[{{"div":{{"key":"md","children":[{{"markdown":{{"source":"{NOTES}"}}}}]}}}}]}}}}"#
    )
}

/// A link the host strips in a search's inline view, which has no session
/// to open it through.
const INLINE_NOTE: &str = "See [docs](https://example.com/docs) for more";

/// An inline view of the package's `pic.png` above a note with a link,
/// whose markdown stands in a `div` keyed `note`: its path is
/// `/#0/note/#0`.
fn inline_view() -> Tree {
    format!(
        r#"{{"key":"picture","title":"Picture","score":500,"content":{{"div":{{"children":[{{"image":{{"source":{{"asset":"pic.png"}},"alt":{{"text":"A red picture"}}}}}},{{"div":{{"key":"note","children":[{{"markdown":{{"source":"{INLINE_NOTE}"}}}}]}}}}]}}}}}}"#
    )
}

impl QueryGuest for Images {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        QueryResponse {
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

    fn close(_session: u64, _info: torchsnap::gadget::ui_types::CloseInfo) {}
}
