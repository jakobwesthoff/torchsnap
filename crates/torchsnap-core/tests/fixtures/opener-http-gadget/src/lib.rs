// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Opener/HTTP Test Gadget
//
// Test-only WASM gadget used by the Rust test suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the `opener`
// and `http` host interfaces via `messaging::handle-message`
// dispatch so tests get a clean `Result<String, String>`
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
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{CatalogEntry, Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use torchsnap::gadget::ui_types::Effect;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;
use torchsnap::host::http::fetch;
use torchsnap::host::http_types::{HttpMethod, HttpRequest};
use torchsnap::host::opener::open_url;

struct OpenerHttpPlugin;

export!(OpenerHttpPlugin);

impl LifecycleGuest for OpenerHttpPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl SettingEventsGuest for OpenerHttpPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for OpenerHttpPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for OpenerHttpPlugin {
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

impl MessagingGuest for OpenerHttpPlugin {
    /// Dispatch table for test commands:
    ///
    /// - `"opener.open-url"` — opens `payload` as a URL via the
    ///   `opener` host interface. Returns `"ok"` on success.
    ///
    /// - `"http.get"` — issues a GET request to `payload` via the
    ///   `http` host interface. Returns `"status:<N>"` on success,
    ///   propagates the `http-error` message on failure.
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        match method.as_str() {
            "opener.open-url" => {
                open_url(&payload).map_err(|e| format!("{e:?}"))?;
                Ok("ok".to_string())
            }
            "http.get" => {
                let request = HttpRequest {
                    url: payload,
                    method: HttpMethod::Get,
                    headers: vec![],
                    body: None,
                    timeout_ms: None,
                    max_body_size: None,
                    insecure_tls: false,
                };
                let resp = fetch(&request).map_err(|e| format!("{e:?}"))?;
                Ok(format!("status:{}", resp.status))
            }
            _ => Err(format!("unknown method: {method}")),
        }
    }
}

impl TasksGuest for OpenerHttpPlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for OpenerHttpPlugin {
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
                GadgetEvent::Action(command) => {
                    effects.extend(<Self as SearchGuest>::execute(command)?)
                }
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
