// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Trapping-Calls Test Gadget
//
// Variant of `minimal-gadget` whose guest exports panic when they
// are called with the argument `trap`. A panic in a wasm guest is
// an `unreachable` instruction, so the host sees a trap instead of
// an `Err`.
// =========================================================

use std::sync::atomic::{AtomicU32, Ordering};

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

/// The argument that makes a call trap.
const TRAP: &str = "trap";

/// How often `enable()` ran in this instance; a fresh instance starts
/// at zero, which is how a test tells it from the one before.
static ENABLES: AtomicU32 = AtomicU32::new(0);

struct TrappingCallsPlugin;

export!(TrappingCallsPlugin);

fn trap_on(argument: &str, call: &str) {
    if argument == TRAP {
        panic!("trapping-calls-gadget: {call}() intentionally traps");
    }
}

impl LifecycleGuest for TrappingCallsPlugin {
    fn enable() -> Result<(), String> {
        ENABLES.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for TrappingCallsPlugin {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let query = request.query;
        trap_on(&query, "search");
        QueryResponse {
            results: None,
            inline: None,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
fn probe(method: String, _payload: String) -> Result<String, String> {
    trap_on(&method, "probe");
    if method == "count" {
        return Ok(ENABLES.load(Ordering::SeqCst).to_string());
    }
    Ok(String::new())
}

fn on_setting_changed(key: String, _value: String) {
    trap_on(&key, "on_setting_changed");
}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    trap_on(&id, "shortcut_pressed");
    Err(format!("declares no shortcuts: {id}"))
}

fn run_task(task_id: String) -> Result<(), String> {
    trap_on(&task_id, "run_task");
    Ok(())
}

fn execute(command: String) -> Result<Vec<Effect>, String> {
    trap_on(&command, "execute");
    Ok(Vec::new())
}

impl GadgetEventsGuest for TrappingCallsPlugin {
    // Each case runs the fixture's function for it.
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
        for event in events {
            match event {
                GadgetEvent::Action(command) => match command.split_once('\n') {
                    Some((method, payload)) => effects.push(Effect::ShowMessage(probe(
                        method.to_owned(),
                        payload.to_owned(),
                    )?)),
                    None => effects.extend(execute(command)?),
                },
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
impl exports::torchsnap::gadget::ui::Guest for TrappingCallsPlugin {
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
