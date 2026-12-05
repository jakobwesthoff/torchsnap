// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that describes the prefix `ps:` but exports no `search`,
// so no query behind the prefix could be answered.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:prefix-without-search/prefix-without-search",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;

struct PrefixWithoutSearch;

export!(PrefixWithoutSearch);

impl LifecycleGuest for PrefixWithoutSearch {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl GadgetEventsGuest for PrefixWithoutSearch {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: vec!["ps:".to_owned()],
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
