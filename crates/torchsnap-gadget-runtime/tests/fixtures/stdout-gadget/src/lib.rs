// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Stdout Test Gadget
//
// Test-only WASM gadget that prints. `enable` writes to stdout and
// stderr, and the `flood` action writes more than the host takes, so
// the runtime tests can follow a gadget's prints into the console.
// The committed `stdout_gadget.wasm` is what the tests load; rebuild
// it with `just build-test-fixtures`.
// =========================================================

use std::io::Write;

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

struct StdoutPlugin;

export!(StdoutPlugin);

impl LifecycleGuest for StdoutPlugin {
    // The unterminated `tail` only leaves the guest's buffer through the
    // explicit flush.
    fn enable() -> Result<(), String> {
        println!("hello from stdout");
        eprintln!("hello from stderr");
        println!();
        println!("windows line\r");
        print!("tail without newline");
        std::io::stdout().flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for StdoutPlugin {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        QueryResponse {
            results: None,
            inline: None,
            wake_gadget: false,
        }
    }
}

fn on_setting_changed(_key: String, _value: String) {}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    Err(format!("declares no shortcuts: {id}"))
}

fn execute(command: String) -> Result<Vec<Effect>, String> {
    if command == "flood" {
        for i in 0..10_000 {
            println!("flood line {i}");
        }
        println!("{}", "x".repeat(100_000));
    }
    Ok(Vec::new())
}

impl GadgetEventsGuest for StdoutPlugin {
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
            wake_gadget: false,
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for StdoutPlugin {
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
