// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that exports `lifecycle` and `gadget-events`. The press of
// `open-settings` answers with the `open-settings` effect.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:events-only/events-only",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::tree::Tree;
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use torchsnap::gadget::ui_types::Effect;

struct EventsOnly;

export!(EventsOnly);

impl LifecycleGuest for EventsOnly {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    match id.as_str() {
        "open-settings" => Ok(vec![Effect::OpenSettings]),
        other => Err(format!("unknown shortcut {other}")),
    }
}

impl GadgetEventsGuest for EventsOnly {
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
        for event in events {
            if let GadgetEvent::Shortcut(id) = event {
                effects.extend(shortcut_pressed(id)?);
            }
        }
        Ok(GadgetUpdate {
            effects: vec![effects],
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
