// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Assets Test Gadget
//
// Test-only WASM gadget used by the Rust test suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the `assets`
// host interface through probes (actions of the form
// `<method>\n<payload>`) so tests get a clean `Result<String, String>` oracle to assert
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

use torchsnap::gadget::tree::Tree;
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::assets::{exists as asset_exists, read as asset_read};

struct AssetsPlugin;

export!(AssetsPlugin);

impl LifecycleGuest for AssetsPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl QueryGuest for AssetsPlugin {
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

fn on_setting_changed(_key: String, _value: String) {}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    Err(format!("declares no shortcuts: {id}"))
}

fn run_task(_task_id: String) -> Result<(), String> {
    Ok(())
}

fn execute(_command: String) -> Result<Vec<Effect>, String> {
    Ok(Vec::new())
}

impl GadgetEventsGuest for AssetsPlugin {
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
impl exports::torchsnap::gadget::ui::Guest for AssetsPlugin {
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
