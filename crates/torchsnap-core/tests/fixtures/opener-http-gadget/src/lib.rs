// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener/HTTP Test Gadget
//
// Test-only WASM gadget used by the Rust test suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the `opener`
// and `http` host interfaces through probes (actions of the form
// `<method>\n<payload>`) so tests get a clean `Result<String, String>`
// oracle to assert against without coupling lifecycle to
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
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::opener::open_url;
use torchsnap::host::path_resolver::resolve;

struct OpenerHttpPlugin;

export!(OpenerHttpPlugin);

impl LifecycleGuest for OpenerHttpPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl SearchGuest for OpenerHttpPlugin {
    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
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
/// Dispatch table for test commands:
///
/// - `"opener.open-url"` — opens `payload` as a URL via the
///   `opener` host interface. Returns `"ok"` on success.
///
/// - `"paths.resolve"` — resolves the template `payload` via the
///   `path-resolver` host interface. Returns the resolved path,
///   or the `resolve-error` as text.
fn probe(method: String, payload: String) -> Result<String, String> {
    match method.as_str() {
        "opener.open-url" => {
            open_url(&payload).map_err(|e| format!("{e:?}"))?;
            Ok("ok".to_string())
        }
        "paths.resolve" => resolve(&payload).map_err(|e| format!("{e:?}")),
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

impl GadgetEventsGuest for OpenerHttpPlugin {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    // Each case runs the fixture's function for it.
    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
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

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for OpenerHttpPlugin {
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
