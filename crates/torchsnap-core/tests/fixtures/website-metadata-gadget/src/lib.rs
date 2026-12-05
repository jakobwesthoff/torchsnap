// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Website-metadata Test Gadget
//
// Test-only WASM gadget used by the Rust integration suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the
// `website-metadata::lookup` host import through probes (actions
// of the form `<method>\n<payload>`) so tests get a clean
// `Result<String, String>` oracle to assert against.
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
use torchsnap::host::website_metadata::{lookup, LookupResult};

struct WebsiteMetadataPlugin;

export!(WebsiteMetadataPlugin);

impl LifecycleGuest for WebsiteMetadataPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl QueryGuest for WebsiteMetadataPlugin {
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
/// Dispatch table for test commands:
///
/// - `"lookup"` — cache-only lookup of `payload`. Returns a
///   compact stringified form of the result so the host test can
///   assert against it without parsing JSON:
///     - `"hit:<title>:<description>:<favicon-tag>"`
///     - `"reachable-no-data"`
///     - `"unreachable"`
///     - `"pending"` (a cold cache)
///   Errors propagate the WIT error variant.
fn probe(method: String, payload: String) -> Result<String, String> {
    match method.as_str() {
        "lookup" => {
            let result = lookup(&payload).map_err(|e| format!("{e:?}"))?;
            Ok(format_result(result))
        }
        other => Err(format!("unknown method: {other}")),
    }
}

/// Compact, parseable serialisation of `LookupResult` for tests.
///
/// `hit` carries title/description/favicon tag separated by colons.
/// Empty strings stand in for `None`. The favicon tag is `asset-icon`
/// for a reference and `none` for a site without one, since the
/// reference is a host temp-dir path not worth asserting against in
/// integration tests.
fn format_result(r: LookupResult) -> String {
    match r {
        LookupResult::Hit(entry) => {
            let title = entry.title.as_deref().unwrap_or("");
            let desc = entry.description.as_deref().unwrap_or("");
            let icon = match entry.favicon {
                Some(_) => "asset-icon",
                None => "none",
            };
            format!("hit:{title}:{desc}:{icon}")
        }
        LookupResult::ReachableNoData => "reachable-no-data".to_string(),
        LookupResult::Unreachable => "unreachable".to_string(),
        LookupResult::Pending => "pending".to_string(),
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

impl GadgetEventsGuest for WebsiteMetadataPlugin {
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
impl exports::torchsnap::gadget::ui::Guest for WebsiteMetadataPlugin {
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
