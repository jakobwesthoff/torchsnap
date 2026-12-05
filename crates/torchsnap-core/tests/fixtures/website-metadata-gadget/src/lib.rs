// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Website-metadata Test Gadget
//
// Test-only WASM gadget used by the Rust integration suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the
// `website-metadata::lookup` host import via
// `messaging::handle-message` dispatch so tests get a clean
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
use torchsnap::host::website_metadata::{lookup, LookupMode, LookupResult};

struct WebsiteMetadataPlugin;

export!(WebsiteMetadataPlugin);

impl LifecycleGuest for WebsiteMetadataPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl SettingEventsGuest for WebsiteMetadataPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for WebsiteMetadataPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for WebsiteMetadataPlugin {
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

impl MessagingGuest for WebsiteMetadataPlugin {
    /// Dispatch table for test commands:
    ///
    /// - `"lookup-blocking"` — blocking-mode lookup of `payload`.
    ///   Returns a compact stringified form of the result so the
    ///   host test can assert against it without parsing JSON:
    ///     - `"hit:<title>:<description>:<favicon-tag>"`
    ///     - `"reachable-no-data"`
    ///     - `"unreachable"`
    ///     - `"pending"` (only ever produced by `lookup-cached`)
    ///   Errors propagate the WIT error variant.
    ///
    /// - `"lookup-cached"` — cached-mode lookup. Same response
    ///   shape; on cold miss the gadget sees `pending`.
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        let mode = match method.as_str() {
            "lookup-blocking" => LookupMode::Blocking,
            "lookup-cached" => LookupMode::Cached,
            other => return Err(format!("unknown method: {other}")),
        };

        let result = lookup(&payload, mode).map_err(|e| format!("{e:?}"))?;
        Ok(format_result(result))
    }
}

impl TasksGuest for WebsiteMetadataPlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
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

impl GadgetEventsGuest for WebsiteMetadataPlugin {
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
