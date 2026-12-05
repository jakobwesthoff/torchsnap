// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Shortcut Test Gadget
//
// Test-only WASM gadget that remembers the last `shortcut_pressed`
// message the host sent it. The bridge discards a press's reply, so
// the tests read the remembered message back through the `last`
// method. A press of the shortcut `refuse` makes the guest answer
// with an error. Every other guest export is a no-op.
//
// Rebuild via `just build-test-fixtures`; the committed
// `shortcut_gadget.wasm` is what the tests load.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
});

use std::sync::Mutex;

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{
    CatalogEntry, Guest as SearchGuest, PostAction, SearchResponse,
};
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

struct ShortcutPlugin;

export!(ShortcutPlugin);

/// The last `shortcut_pressed` message as `method:payload`, or
/// `none` before the first one.
static LAST_PRESS: Mutex<Option<String>> = Mutex::new(None);

impl LifecycleGuest for ShortcutPlugin {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}

    fn on_setting_changed(_key: String, _value: String) {}
}

impl SearchGuest for ShortcutPlugin {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse::Nothing
    }

    fn execute(_command: String) -> Result<PostAction, String> {
        Ok(PostAction::Nothing)
    }
}

impl MessagingGuest for ShortcutPlugin {
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        match method.as_str() {
            "shortcut_pressed" => {
                *LAST_PRESS.lock().expect("single-threaded guest") =
                    Some(format!("{method}:{payload}"));
                if payload.contains("\"refuse\"") {
                    return Err("refused".to_string());
                }
                Ok("null".to_string())
            }
            "last" => {
                let last = LAST_PRESS.lock().expect("single-threaded guest").clone();
                // The reply must be JSON, and the recorded text holds
                // quotes, so it goes out with them escaped.
                let text = last.unwrap_or_else(|| "none".to_string());
                Ok(format!("\"{}\"", text.replace('"', "\\\"")))
            }
            other => Err(format!("unknown method: {other}")),
        }
    }
}

impl TasksGuest for ShortcutPlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}
