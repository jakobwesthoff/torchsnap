// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Command Test Gadget
//
// Test-only WASM gadget used by the Rust test suite in
// `548d921b:src-tauri/src/wasm/runtime.rs`. Exercises the `command`
// host interface via `messaging::handle-message` dispatch
// so tests get a clean `Result<String, String>` oracle to
// assert against.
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
use torchsnap::host::command::run;
use torchsnap::host::command_types::CommandOptions;

struct CommandPlugin;

export!(CommandPlugin);

impl LifecycleGuest for CommandPlugin {
    fn enable() -> Result<(), String> { Ok(()) }
    fn disable() {}
}

impl SettingEventsGuest for CommandPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for CommandPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for CommandPlugin {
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

impl MessagingGuest for CommandPlugin {
    /// Test dispatch table:
    ///
    /// - `"echo"` — run `/bin/echo <payload>`. Returns the captured
    ///   stdout on success. Hits the rule-allowed happy path.
    ///
    /// - `"deny:<binary>"` — run `<binary>` with no args. The
    ///   binary is not in any rule, so the host should return
    ///   `permission-denied`.
    ///
    /// - `"sleep:<seconds>"` — run `/bin/sh -c 'sleep N'` with a
    ///   100ms timeout. Used to exercise the timeout path.
    ///
    /// - `"flood:<bytes>"` — run `/bin/sh -c "head -c N /dev/zero"`
    ///   with a 64-byte output cap. Used to exercise the
    ///   `output-too-large` path.
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        match method.as_str() {
            "echo" => {
                let opts = CommandOptions {
                    args: vec![payload],
                    cwd: None,
                    env: vec![],
                    stdin: None,
                    timeout_ms: Some(5_000),
                    max_output_bytes: None,
                };
                let result = run("/bin/echo", &opts).map_err(|e| format!("{e:?}"))?;
                Ok(String::from_utf8_lossy(&result.stdout).into_owned())
            }

            m if m.starts_with("deny:") => {
                let binary = m.trim_start_matches("deny:");
                let opts = CommandOptions {
                    args: vec![],
                    cwd: None,
                    env: vec![],
                    stdin: None,
                    timeout_ms: Some(5_000),
                    max_output_bytes: None,
                };
                let result = run(binary, &opts).map_err(|e| format!("{e:?}"))?;
                Ok(format!(
                    "unexpected success: status={:?}",
                    result.exit_code
                ))
            }

            m if m.starts_with("sleep:") => {
                let seconds = m.trim_start_matches("sleep:");
                let opts = CommandOptions {
                    args: vec!["-c".to_string(), format!("sleep {seconds}")],
                    cwd: None,
                    env: vec![],
                    stdin: None,
                    timeout_ms: Some(150),
                    max_output_bytes: None,
                };
                let result = run("/bin/sh", &opts).map_err(|e| format!("{e:?}"))?;
                Ok(format!(
                    "unexpected success: status={:?} timed_out={}",
                    result.exit_code, result.timed_out
                ))
            }

            m if m.starts_with("flood:") => {
                let bytes = m.trim_start_matches("flood:");
                let opts = CommandOptions {
                    args: vec!["-c".to_string(), format!("head -c {bytes} /dev/zero")],
                    cwd: None,
                    env: vec![],
                    stdin: None,
                    timeout_ms: Some(5_000),
                    max_output_bytes: Some(64),
                };
                let result = run("/bin/sh", &opts).map_err(|e| format!("{e:?}"))?;
                Ok(format!(
                    "unexpected success: stdout_len={}",
                    result.stdout.len()
                ))
            }

            _ => Err(format!("unknown method: {}", method)),
        }
    }
}

impl TasksGuest for CommandPlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for CommandPlugin {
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
