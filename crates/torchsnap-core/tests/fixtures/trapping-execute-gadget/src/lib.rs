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
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{
    CatalogEntry, Guest as SearchGuest, PostAction, SearchResponse,
};
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

struct TrappingExecutePlugin;

export!(TrappingExecutePlugin);

impl LifecycleGuest for TrappingExecutePlugin {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}

    fn on_setting_changed(_key: String, _value: String) {}

    fn shortcut_pressed(id: String) -> Result<PostAction, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for TrappingExecutePlugin {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse::Nothing
    }

    fn execute(_command: String) -> Result<PostAction, String> {
        panic!("trapping-execute-gadget: execute() intentionally traps")
    }
}

impl MessagingGuest for TrappingExecutePlugin {
    fn handle_message(_method: String, _payload: String) -> Result<String, String> {
        Ok(String::new())
    }
}

impl TasksGuest for TrappingExecutePlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}
