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

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use torchsnap::gadget::ui_types::Effect;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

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

impl SettingEventsGuest for TrappingCallsPlugin {
    fn on_setting_changed(key: String, _value: String) {
        trap_on(&key, "on_setting_changed");
    }
}

impl ShortcutsGuest for TrappingCallsPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        trap_on(&id, "shortcut_pressed");
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for TrappingCallsPlugin {
    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        trap_on(&query, "search");
        SearchResponse {
            results: None,
            inline: None,
            props: Vec::new(),
        }
    }

    fn execute(command: String) -> Result<Vec<Effect>, String> {
        trap_on(&command, "execute");
        Ok(Vec::new())
    }
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
fn probe(method: String, _payload: String) -> Result<String, String> {
    trap_on(&method, "handle_message");
    if method == "count" {
        return Ok(ENABLES.load(Ordering::SeqCst).to_string());
    }
    Ok(String::new())
}

impl MessagingGuest for TrappingCallsPlugin {
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        probe(method, payload)
    }
}

impl TasksGuest for TrappingCallsPlugin {
    fn run_task(task_id: String) -> Result<(), String> {
        trap_on(&task_id, "run_task");
        Ok(())
    }
}

impl GadgetEventsGuest for TrappingCallsPlugin {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    // The cases a gadget-events call carries run the same code as the
    // export of their own interface, so the fixture answers a case the
    // way it always answered the old call.
    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        let mut effects = Vec::new();
        for event in events {
            match event {
                GadgetEvent::Action(command) => match command.split_once('\n') {
                    Some((method, payload)) => effects.push(Effect::ShowMessage(probe(
                        method.to_owned(),
                        payload.to_owned(),
                    )?)),
                    None => effects.extend(<Self as SearchGuest>::execute(command)?),
                },
                GadgetEvent::Shortcut(id) => {
                    effects.extend(<Self as ShortcutsGuest>::shortcut_pressed(id)?)
                }
                GadgetEvent::Scheduled(id) => <Self as TasksGuest>::run_task(id)?,
                GadgetEvent::SettingChanged(change) => {
                    <Self as SettingEventsGuest>::on_setting_changed(change.key, change.value)
                }
                _ => {}
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}
