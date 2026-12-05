// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that describes the prefix `=x`, under the calculator's
// bundled `=`, and answers nothing.

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};

struct UnderBundled;

export!(UnderBundled);

impl LifecycleGuest for UnderBundled {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SearchGuest for UnderBundled {
    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
            results: None,
            inline: None,
            props: Vec::new(),
        }
    }
}

impl GadgetEventsGuest for UnderBundled {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: vec!["=x".to_owned()],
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
