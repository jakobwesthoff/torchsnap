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

pub fn handle_message<G: Gadget>(method: String, payload: String) -> Result<String, String> {
    runtime::message::<G>(&method, &payload)
}
