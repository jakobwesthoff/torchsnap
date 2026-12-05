// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Shortcut Test Gadget
//
// Test-only WASM gadget that remembers the id of the last
// `shortcut-pressed` call. A press of `open-history` answers with the
// `open-settings` post-action, a press of `refuse` with an error and
// every other press with `nothing`. The tests read the remembered id
// back through the `last` message. Every other guest export is a
// no-op.
//
// Rebuild via `just build-test-fixtures`; the committed
// `shortcut_gadget.wasm` is what the tests load.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use std::sync::Mutex;

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{CatalogEntry, Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use torchsnap::gadget::ui_types::Effect;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

struct ShortcutPlugin;

export!(ShortcutPlugin);

/// The id of the last press, or `none` before the first one.
static LAST_PRESS: Mutex<Option<String>> = Mutex::new(None);

impl LifecycleGuest for ShortcutPlugin {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SettingEventsGuest for ShortcutPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for ShortcutPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        *LAST_PRESS.lock().expect("single-threaded guest") = Some(id.clone());
        match id.as_str() {
            "open-history" => Ok(vec![Effect::OpenSettings]),
            "refuse" => Err("refused".to_string()),
            _ => Ok(Vec::new()),
        }
    }
}

impl SearchGuest for ShortcutPlugin {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse::Nothing
    }

    fn execute(_command: String) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }
}

impl MessagingGuest for ShortcutPlugin {
    fn handle_message(method: String, _payload: String) -> Result<String, String> {
        match method.as_str() {
            "last" => {
                let last = LAST_PRESS.lock().expect("single-threaded guest").clone();
                // The reply must be JSON, so the id goes out as a string.
                let text = last.unwrap_or_else(|| "none".to_string());
                Ok(format!("\"{text}\""))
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

impl GadgetEventsGuest for ShortcutPlugin {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn update(_events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        Err("gadget events are not wired yet".to_owned())
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}
