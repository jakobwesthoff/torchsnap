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
//
// `entries()` takes no argument, so it traps once
// `on_setting_changed("trap_entries", ..)` armed it.
// =========================================================

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{
    CatalogEntry, Guest as SearchGuest, PostAction, SearchResponse,
};
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

/// The argument that makes a call trap.
const TRAP: &str = "trap";

/// How often `enable()` ran in this instance; a fresh instance starts
/// at zero, which is how a test tells it from the one before.
static ENABLES: AtomicU32 = AtomicU32::new(0);

/// Whether `entries()` traps.
static TRAP_ENTRIES: AtomicBool = AtomicBool::new(false);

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

    fn on_setting_changed(key: String, _value: String) {
        trap_on(&key, "on_setting_changed");
        if key == "trap_entries" {
            TRAP_ENTRIES.store(true, Ordering::SeqCst);
        }
    }

    fn shortcut_pressed(id: String) -> Result<PostAction, String> {
        trap_on(&id, "shortcut_pressed");
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for TrappingCallsPlugin {
    fn entries() -> Vec<CatalogEntry> {
        if TRAP_ENTRIES.load(Ordering::SeqCst) {
            panic!("trapping-calls-gadget: entries() intentionally traps");
        }
        Vec::new()
    }

    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        trap_on(&query, "search");
        SearchResponse::Nothing
    }

    fn execute(command: String) -> Result<PostAction, String> {
        trap_on(&command, "execute");
        Ok(PostAction::Nothing)
    }
}

impl MessagingGuest for TrappingCallsPlugin {
    fn handle_message(method: String, _payload: String) -> Result<String, String> {
        trap_on(&method, "handle_message");
        if method == "count" {
            return Ok(ENABLES.load(Ordering::SeqCst).to_string());
        }
        Ok(String::new())
    }
}

impl TasksGuest for TrappingCallsPlugin {
    fn run_task(task_id: String) -> Result<(), String> {
        trap_on(&task_id, "run_task");
        Ok(())
    }
}
