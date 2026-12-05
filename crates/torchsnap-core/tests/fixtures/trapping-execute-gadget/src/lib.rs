// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Trapping-Execute Test Gadget
//
// Variant of `minimal-gadget` whose guest `search::execute`
// panics. A panic in a wasm guest is an `unreachable`
// instruction, so the host sees a trap instead of an `Err`.
//
// All other guest exports are no-ops.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use torchsnap::gadget::tree::Tree;
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::ui_types::Effect;

struct TrappingExecutePlugin;

export!(TrappingExecutePlugin);

impl LifecycleGuest for TrappingExecutePlugin {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for TrappingExecutePlugin {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        QueryResponse {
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
    panic!("trapping-execute-gadget: execute() intentionally traps")
}

impl GadgetEventsGuest for TrappingExecutePlugin {
    // Each case runs the fixture's function for it.
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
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
            effects: vec![effects],
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for TrappingExecutePlugin {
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

    fn close(_session: u64, _info: torchsnap::gadget::ui_types::CloseInfo) {}
}
