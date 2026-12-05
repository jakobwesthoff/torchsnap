// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Requests Test Gadget
//
// Starts a one-hour sleep from the exports a test asks for and says
// what the host answered. Every other export is a no-op.
// =========================================================

use std::sync::Mutex;

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{CatalogEntry, Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::requests;

const HOUR_MS: u32 = 3_600_000;

/// What `describe` recorded, oldest first.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct RequestsGadget;

export!(RequestsGadget);

/// Tries to start the sleep and says what the host answered.
fn try_sleep() -> String {
    match requests::start_sleep(HOUR_MS) {
        Ok(_) => "started".to_owned(),
        Err(error) => error,
    }
}

/// What the settings action `item` answers.
fn settings_action_effects(item: &str) -> Vec<Effect> {
    match item {
        "blank" => vec![Effect::ShowMessage("  ".to_owned())],
        "clear-problem" => vec![Effect::ClearProblem],
        "dismiss" => vec![Effect::Dismiss],
        "problem" => vec![Effect::ReportProblem("it broke".to_owned())],
        "refresh" => vec![Effect::RefreshSearch],
        "two-messages" => vec![
            Effect::ShowMessage("first failure".to_owned()),
            Effect::ShowMessage("second failure".to_owned()),
        ],
        _ => Vec::new(),
    }
}

impl LifecycleGuest for RequestsGadget {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SettingEventsGuest for RequestsGadget {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for RequestsGadget {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for RequestsGadget {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        if query == "go" {
            try_sleep();
        }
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

impl MessagingGuest for RequestsGadget {
    fn handle_message(_method: String, _payload: String) -> Result<String, String> {
        Ok(String::new())
    }
}

impl TasksGuest for RequestsGadget {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for RequestsGadget {
    fn describe() -> GadgetInfo {
        let answer = try_sleep();
        LOG.lock()
            .expect("the guest is single threaded")
            .push(format!("describe: {answer}"));
        GadgetInfo {
            prefixes: vec!["rq:".to_owned()],
            props: Vec::new(),
        }
    }

    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        // A settings action answers the effects its name says, unfiltered:
        // the SDK would have judged some of them before the host sees them.
        let effects = events
            .iter()
            .flat_map(|event| match event {
                GadgetEvent::SettingsAction(item) => settings_action_effects(item),
                _ => Vec::new(),
            })
            .collect();
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(item: String) -> Result<Vec<StatRow>, String> {
        match item.as_str() {
            "start" => Ok(vec![StatRow {
                label: "start".to_owned(),
                value: try_sleep(),
            }]),
            "log" => Ok(LOG
                .lock()
                .expect("the guest is single threaded")
                .iter()
                .enumerate()
                .map(|(index, line)| StatRow {
                    label: index.to_string(),
                    value: line.clone(),
                })
                .collect()),
            other => Err(format!("unknown item {other}")),
        }
    }
}
