// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One function per export of the WIT world, generic over the gadget.
//!
//! `define_gadget!` wires each generated guest trait to these. They turn
//! what the host sends (strings, WIT records) into the gadget's own types,
//! call the typed core in [`crate::runtime`] and turn the answer back.

use torchsnap_gadget_ui::Effect;

use crate::exports::torchsnap::gadget::search as wit_search;
use crate::runtime::{self, Entry};
use crate::settings_page::ActionReply;
use crate::wit_ui_types::Effect as WitEffect;
use crate::{Gadget, GadgetEvent, data, effects, search};

pub fn enable<G: Gadget>() -> Result<(), String> {
    runtime::start::<G>().map(|_| ())
}

pub fn disable<G: Gadget>() {
    runtime::stop();
}

pub fn entries<G: Gadget>() -> Vec<wit_search::CatalogEntry> {
    let Ok(entries) = runtime::catalog::<G>() else {
        return Vec::new();
    };
    let (entries, errors) = search::encode_catalog_entries(entries);
    search::log_dropped_entries(&errors);
    entries
}

pub fn search<G: Gadget>(
    query: String,
    matched_prefix: Option<String>,
) -> wit_search::SearchResponse {
    let Ok(done) = runtime::search::<G>(&query, matched_prefix.as_deref()) else {
        return wit_search::SearchResponse::Nothing;
    };
    let (response, errors) = search::encode_response(done.value);
    search::log_dropped_entries(&errors);
    response
}

/// Run the action behind `command`. A `show_message` in the answer is the
/// action's failure: the host shows what `execute` fails with, and has no
/// line yet for a message of its own. The other effects of such an answer
/// are dropped, since a failed action returns no effects.
pub fn execute<G: Gadget>(command: String) -> Result<Vec<WitEffect>, String> {
    let message =
        data::decode::<G::Msg>(&command).map_err(|error| format!("command decode: {error}"))?;
    let done = runtime::dispatch::<G>(Entry::Result, GadgetEvent::Msg(message))
        .map_err(|why| why.to_string())?;
    let effects = done.value.into_effects();

    let failure = effects.iter().find_map(|effect| match effect {
        Effect::ShowMessage(text) => Some(text.clone()),
        _ => None,
    });
    let Some(failure) = failure else {
        return Ok(effects::encode_effects(effects));
    };
    for effect in effects
        .iter()
        .filter(|effect| !matches!(effect, Effect::ShowMessage(_)))
    {
        let name = effect.name();
        crate::warn!(
            effect = name;
            "Dropped the {name} effect: the action ended with a message, which is the action's failure"
        );
    }
    Err(failure)
}

pub fn shortcut_pressed<G: Gadget>(id: String) -> Result<Vec<WitEffect>, String> {
    let done = runtime::dispatch::<G>(Entry::Shortcut, GadgetEvent::Shortcut(id))
        .map_err(|why| why.to_string())?;
    Ok(effects::encode_cmd(done.value))
}

/// `value` is the JSON the host holds for the setting.
pub fn on_setting_changed<G: Gadget>(key: String, value: String) {
    let value = match serde_json::from_str(&value) {
        Ok(value) => value,
        Err(error) => {
            crate::warn!(
                key = key.as_str();
                "Dropped the change of setting `{key}`: its value is not JSON ({error})"
            );
            return;
        }
    };
    // A call that cannot reach the gadget has written its own warn.
    let _ = runtime::dispatch::<G>(Entry::Setting, GadgetEvent::Setting { key, value });
}

pub fn run_task<G: Gadget>(task_id: String) -> Result<(), String> {
    runtime::dispatch::<G>(Entry::Scheduled, GadgetEvent::Scheduled(task_id))
        .map(|_| ())
        .map_err(|why| why.to_string())
}

// =========================================================
// Settings page calls
//
// The settings page asks a gadget for its `stats` items and runs its
// `action` items through `messaging.handle-message`, with the item's
// `message` value as the method, which starts with `settings_`. The
// payload names the kind of item, since both kinds share the method
// namespace: `{"kind":"stats"}` or `{"kind":"action"}`. The call becomes
// `Gadget::stats` or `GadgetEvent::SettingsAction`.
// =========================================================

/// The answer an action gives the page when its message is blank, so the
/// page never shows an error without a text.
const BLANK_FAILURE: &str = "The settings action failed";

enum SettingsKind {
    Stats,
    Action,
}

/// What the payload of a `settings_` call says about its item. `None`
/// when it names no kind at all.
fn settings_kind(method: &str, payload: &str) -> Result<Option<SettingsKind>, String> {
    let invalid = |why: &str| format!("invalid settings call `{method}`: {why}");
    let payload: serde_json::Value =
        serde_json::from_str(payload).map_err(|error| invalid(&error.to_string()))?;
    let object = payload
        .as_object()
        .ok_or_else(|| invalid("the payload is not an object"))?;
    match object.get("kind").map(|kind| kind.as_str()) {
        None => Ok(None),
        Some(Some("stats")) => Ok(Some(SettingsKind::Stats)),
        Some(Some("action")) => Ok(Some(SettingsKind::Action)),
        Some(_) => Err(invalid("`kind` is neither \"stats\" nor \"action\"")),
    }
}

pub fn handle_message<G: Gadget>(method: String, payload: String) -> Result<String, String> {
    if !method.starts_with("settings_") {
        return runtime::message::<G>(&method, &payload);
    }
    match settings_kind(&method, &payload)? {
        Some(SettingsKind::Stats) => settings_stats::<G>(&method),
        Some(SettingsKind::Action) => settings_action::<G>(&method),
        None => runtime::message::<G>(&method, &payload),
    }
}

fn settings_stats<G: Gadget>(item: &str) -> Result<String, String> {
    let rows = runtime::stats::<G>(item)?;
    Ok(serde_json::Value::from(rows).to_string())
}

/// Run an `action` item. The page has no line for a message of its own, so
/// until the host reads effects from `gadget-events` a `show_message` is
/// the action's failure, the way `execute` treats it: the page shows what
/// the call fails with, red and kept until the next run. The first message
/// is the failure. The effects the settings window cannot use are already
/// dropped by the runtime's gate; an effect beside a message is dropped
/// here, since a failed call carries none.
fn settings_action<G: Gadget>(item: &str) -> Result<String, String> {
    let done = runtime::dispatch::<G>(
        Entry::SettingsAction,
        GadgetEvent::SettingsAction(item.to_owned()),
    )
    .map_err(|why| why.to_string())?;
    let mut messages = done
        .value
        .into_effects()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::ShowMessage(text) => Some(text),
            _ => None,
        });
    let Some(failure) = messages.next() else {
        return Ok(serde_json::Value::from(ActionReply::done()).to_string());
    };
    for _ in messages {
        crate::warn!(
            effect = "show-message";
            "Dropped the show-message effect: a settings action shows one message, and the first one counts"
        );
    }
    Err(if failure.trim().is_empty() {
        BLANK_FAILURE.to_owned()
    } else {
        failure
    })
}
