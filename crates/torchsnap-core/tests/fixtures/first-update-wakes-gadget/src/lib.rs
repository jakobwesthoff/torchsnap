// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// First-Update-Wakes Test Gadget
//
// Variant of `minimal-gadget` whose first `gadget-events.update` (the call
// with no events that the enable flow makes) sets `wake-gadget`. The next
// call with no events answers a `refresh-search` effect, so a test can see
// that the wake was honoured.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use torchsnap::gadget::ui_types::Effect;

struct FirstUpdateWakesPlugin;

export!(FirstUpdateWakesPlugin);

impl LifecycleGuest for FirstUpdateWakesPlugin {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SearchGuest for FirstUpdateWakesPlugin {
    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
            results: None,
            inline: None,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

fn on_setting_changed(_key: String, _value: String) {}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    Err(format!("declares no shortcuts: {id}"))
}

fn run_task(_task_id: String) -> Result<(), String> {
    Ok(())
}

fn execute(_command: String) -> Result<Vec<Effect>, String> {
    Ok(Vec::new())
}

impl GadgetEventsGuest for FirstUpdateWakesPlugin {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    // Each case runs the fixture's function for it.
    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        let mut effects = Vec::new();
        let mut wake_gadget = false;
        if events.is_empty() {
            // The first call with no events asks for another one. The
            // second answers with the effect a test waits for.
            static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                wake_gadget = true;
            } else {
                effects.push(Effect::RefreshSearch);
            }
        }
        for event in events {
            match event {
                GadgetEvent::Action(command) => {
                    effects.extend(execute(command)?)
                }
                GadgetEvent::Shortcut(id) => {
                    effects.extend(shortcut_pressed(id)?)
                }
                GadgetEvent::Scheduled(id) => run_task(id)?,
                GadgetEvent::SettingChanged(change) => {
                    on_setting_changed(change.key, change.value)
                }
                _ => {}
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget,
            props: Vec::new(),
        })
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for FirstUpdateWakesPlugin {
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

    fn close(_session: u64) {}
}
