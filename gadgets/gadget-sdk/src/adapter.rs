// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One function per export of the WIT world, generic over the gadget.
//!
//! `define_gadget!` wires each generated guest trait to these. They turn
//! what the host sends (strings, WIT records) into the gadget's own types,
//! call the typed core in [`crate::runtime`] and turn the answer back.

use torchsnap_gadget_ui::Effect;

use crate::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::exports::torchsnap::gadget::search as wit_search;
use crate::runtime::{self, Entry};
use crate::wit_ui_types::Effect as WitEffect;
use crate::{Gadget, GadgetEvent, data, effects, executor, search};

pub fn enable<G: Gadget>() -> Result<(), String> {
    runtime::start::<G>()?;
    // The tasks of `start` run now, so what they ask of the host is ready
    // for the first `update`.
    let driven = runtime::drive::<G>();
    runtime::hold(driven.effects);
    Ok(())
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
    // Tasks the search started run to their first wait before the answer
    // leaves. What they ask of the host waits for the next `update`, and
    // so does a task still ready after the round bound: the answer tells
    // the host to call it.
    let driven = runtime::drive::<G>();
    runtime::hold(driven.effects);
    let (response, errors) = search::encode_response(done.value);
    search::log_dropped_entries(&errors);
    match (response, driven.more) {
        (wit_search::SearchResponse::Nothing, true) => wit_search::SearchResponse::NothingAndWake,
        (wit_search::SearchResponse::Results(rows), true) => {
            wit_search::SearchResponse::ResultsAndWake(rows)
        }
        (response, _) => response,
    }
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

/// The answer of an action that worked: the page reads an empty object as
/// nothing to report.
const ACTION_DONE: &str = "{}";

enum SettingsKind {
    Stats,
    Action,
}

/// What the payload of a `settings_` call says about its item.
fn settings_kind(method: &str, payload: &str) -> Result<SettingsKind, String> {
    let invalid = |why: &str| format!("invalid settings call `{method}`: {why}");
    let payload: serde_json::Value =
        serde_json::from_str(payload).map_err(|error| invalid(&error.to_string()))?;
    let kind = payload
        .as_object()
        .ok_or_else(|| invalid("the payload is not an object"))?
        .get("kind")
        .ok_or_else(|| invalid("the payload names no `kind`"))?;
    match kind.as_str() {
        Some("stats") => Ok(SettingsKind::Stats),
        Some("action") => Ok(SettingsKind::Action),
        _ => Err(invalid("`kind` is neither \"stats\" nor \"action\"")),
    }
}

pub fn handle_message<G: Gadget>(method: String, payload: String) -> Result<String, String> {
    if !method.starts_with("settings_") {
        return runtime::message::<G>(&method, &payload);
    }
    match settings_kind(&method, &payload)? {
        SettingsKind::Stats => settings_stats::<G>(&method),
        SettingsKind::Action => settings_action::<G>(&method),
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
        return Ok(ACTION_DONE.to_owned());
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

// =========================================================
// gadget-events
//
// One `update` call carries every event that waited, oldest first. Each
// event runs the gadget's `update` and then the executor, so a task a
// handler spawned is polled before the next event, and the message of a
// task that finished takes the place its completion had in the order.
// A call with no events runs the executor once, which is how a task that
// was left ready by an earlier call or woken from outside gets its turn.
// =========================================================

pub fn describe<G: Gadget>() -> wit_events::GadgetInfo {
    wit_events::GadgetInfo {
        prefixes: G::PREFIXES
            .iter()
            .map(|prefix| (*prefix).to_owned())
            .collect(),
        props: Vec::new(),
    }
}

pub fn gadget_events_stats<G: Gadget>(item: String) -> Result<Vec<wit_events::StatRow>, String> {
    let rows = runtime::stats::<G>(&item)?;
    Ok(rows
        .into_rows()
        .into_iter()
        .map(|row| wit_events::StatRow {
            label: row.label,
            value: row.value,
        })
        .collect())
}

pub fn gadget_events_update<G: Gadget>(
    events: Vec<wit_events::GadgetEvent>,
) -> Result<wit_events::GadgetUpdate, String> {
    let alone = events.len() == 1;
    let mut effects = runtime::take_held_effects();
    let mut more = false;
    let mut absorb = |driven: runtime::Driven| {
        more |= driven.more;
        effects.extend(driven.effects);
    };
    if events.is_empty() {
        absorb(runtime::drive::<G>());
    }
    for event in events {
        match event {
            wit_events::GadgetEvent::Completed(request) => executor::deliver(request),
            event => match decode_event::<G>(event) {
                Ok(Some((entry, event))) => {
                    absorb(runtime::Driven {
                        effects: events_effects::<G>(entry, event),
                        ..runtime::Driven::default()
                    });
                }
                Ok(None) => {}
                // A direct event runs alone, and its caller is told. In a
                // batch the one event is the loss and the rest still run.
                Err(why) if alone => return Err(why),
                Err(why) => crate::warn!("Dropped an event of the update: {why}"),
            },
        }
        absorb(runtime::drive::<G>());
    }
    let subscriptions = runtime::subscriptions::<G>()
        .map(effects::encode_subscriptions)
        .unwrap_or_default();
    Ok(wit_events::GadgetUpdate {
        effects: effects::encode_effects(effects),
        subscriptions,
        wake: Vec::new(),
        wake_gadget: more,
        props: Vec::new(),
    })
}

/// The gadget's event and the entry point it counts as; `None` for an
/// event that is dropped without being an error.
type Decoded<M> = Option<(Entry, GadgetEvent<M>)>;

/// Read one event of the batch.
fn decode_event<G: Gadget>(event: wit_events::GadgetEvent) -> Result<Decoded<G::Msg>, String> {
    use wit_events::GadgetEvent as Wit;
    let decoded = match event {
        Wit::Action(command) => {
            let message = data::decode::<G::Msg>(&command)
                .map_err(|error| format!("command decode: {error}"))?;
            (Entry::Result, GadgetEvent::Msg(message))
        }
        Wit::SettingsAction(item) => (Entry::SettingsAction, GadgetEvent::SettingsAction(item)),
        Wit::SettingChanged(change) => {
            let value = serde_json::from_str(&change.value).map_err(|error| {
                format!(
                    "the change of setting `{}` is dropped: its value is not JSON ({error})",
                    change.key
                )
            })?;
            (
                Entry::Setting,
                GadgetEvent::Setting {
                    key: change.key,
                    value,
                },
            )
        }
        Wit::Shortcut(id) => (Entry::Shortcut, GadgetEvent::Shortcut(id)),
        Wit::Scheduled(id) => (Entry::Scheduled, GadgetEvent::Scheduled(id)),
        Wit::Tick(key) => match runtime::tick_message::<G>(&key) {
            Ok(Some(message)) => (Entry::Tick, GadgetEvent::Msg(message)),
            // The timer left the subscriptions while its tick waited.
            Ok(None) => return Ok(None),
            Err(why) => return Err(why.to_string()),
        },
        Wit::Extension(extension) => {
            let kind = extension.kind;
            crate::warn!(kind = kind.as_str(); "Dropped the event of kind `{kind}`: this SDK does not know it");
            return Ok(None);
        }
        // Delivered by the caller, which never passes it here.
        Wit::Completed(_) => return Ok(None),
    };
    Ok(Some(decoded))
}

/// Run one event and return the effects the host may honour. A call that
/// cannot reach the gadget has written its own warn.
fn events_effects<G: Gadget>(entry: Entry, event: GadgetEvent<G::Msg>) -> Vec<Effect> {
    let Ok(done) = runtime::dispatch::<G>(entry, event) else {
        return Vec::new();
    };
    let effects = done.value.into_effects();
    if entry == Entry::SettingsAction {
        return one_failure(effects);
    }
    effects
}

/// A settings action shows one message under its item: the first, and a
/// blank one becomes the generic failure. The other messages are dropped
/// with a warn record.
fn one_failure(effects: Vec<Effect>) -> Vec<Effect> {
    let mut seen = false;
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::ShowMessage(_) if seen => {
                crate::warn!(
                    effect = "show-message";
                    "Dropped the show-message effect: a settings action shows one message, and the first one counts"
                );
                None
            }
            Effect::ShowMessage(text) => {
                seen = true;
                Some(Effect::ShowMessage(if text.trim().is_empty() {
                    BLANK_FAILURE.to_owned()
                } else {
                    text
                }))
            }
            other => Some(other),
        })
        .collect()
}

#[cfg(test)]
#[path = "adapter_tests.rs"]
mod tests;
