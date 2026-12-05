// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Assets Test Gadget
//
// Test-only WASM gadget used by the Rust test suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the `assets`
// host interface via `messaging::handle-message` dispatch so
// tests get a clean `Result<String, String>` oracle to assert
// against without coupling the lifecycle exports to
// test-only behavior.
//
// Rebuild via `just build-test-fixtures` whenever the shared
// WIT world changes.
// =========================================================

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
use torchsnap::host::assets::{exists as asset_exists, read as asset_read};

struct AssetsPlugin;

export!(AssetsPlugin);

impl LifecycleGuest for AssetsPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl SettingEventsGuest for AssetsPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for AssetsPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for AssetsPlugin {
    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
            results: None,
            inline: None,
            props: Vec::new(),
        }
    }

    fn execute(_command: String) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
///
/// Dispatch table:
///
/// - `"assets.read"` — payload is the path. On success returns
///   the bytes interpreted as UTF-8; on failure returns
///   `format!("{:?}", e)` so tests can match on the error
///   variant name.
///
/// - `"assets.read-len"` — like `assets.read` but returns just
///   `format!("len:{}", bytes.len())`. Used to verify binary
///   fidelity without round-tripping through UTF-8.
///
/// - `"assets.exists"` — payload is the path. Returns `"true"`
///   or `"false"`; on error returns `format!("{:?}", e)`.
fn probe(method: String, payload: String) -> Result<String, String> {
    match method.as_str() {
        "assets.read" => {
            let bytes = asset_read(&payload).map_err(|e| format!("{e:?}"))?;
            String::from_utf8(bytes).map_err(|e| format!("utf-8 decode: {e}"))
        }
        "assets.read-len" => {
            let bytes = asset_read(&payload).map_err(|e| format!("{e:?}"))?;
            Ok(format!("len:{}", bytes.len()))
        }
        "assets.exists" => {
            let present = asset_exists(&payload).map_err(|e| format!("{e:?}"))?;
            Ok(if present { "true".to_string() } else { "false".to_string() })
        }
        _ => Err(format!("unknown method: {method}")),
    }
}

impl MessagingGuest for AssetsPlugin {
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        probe(method, payload)
    }
}

impl TasksGuest for AssetsPlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for AssetsPlugin {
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
