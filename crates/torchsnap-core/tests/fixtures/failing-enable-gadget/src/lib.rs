// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Failing-Enable Test Gadget
//
// Variant of `minimal-gadget` whose guest `lifecycle::enable`
// returns `Err`. Used by the bridge test suite to drive the
// "guest enable() failed → bridge drops the instance" path.
//
// The guest's `Err` surfaces as an `Err` from
// `WasmGadgetInstance::enable()`. That is the signal the
// bridge uses to tear the instance back down to `None`.
//
// All other guest exports are no-ops — the fixture is only
// interesting during `enable()`, and the other methods exist
// only to satisfy the WIT world's `export` requirement.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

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

struct FailingEnablePlugin;

export!(FailingEnablePlugin);

impl LifecycleGuest for FailingEnablePlugin {
    fn enable() -> Result<(), String> {
        Err("failing-enable-gadget: enable() intentionally fails".into())
    }

    fn disable() {}
}

impl SettingEventsGuest for FailingEnablePlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for FailingEnablePlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for FailingEnablePlugin {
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

impl MessagingGuest for FailingEnablePlugin {
    fn handle_message(_method: String, _payload: String) -> Result<String, String> {
        Ok(String::new())
    }
}

impl TasksGuest for FailingEnablePlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for FailingEnablePlugin {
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
