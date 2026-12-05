// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One function per export of the WIT world, generic over the gadget.
//!
//! `define_gadget!` wires each generated guest trait to these. They turn
//! what the host sends (strings, WIT records) into the gadget's own types,
//! call the typed core in [`crate::runtime`] and turn the answer back.
//!
//! The entry points of the old exports (`execute`, `shortcut_pressed`,
//! `on_setting_changed`, `run_task`) never drive tasks: a command of
//! theirs that starts one drops it with a warn record. The host calls
//! none of them, so they do not publish the catalog either.
//!
//! The entry points that can change the gadget's value (`enable`,
//! `search`, `gadget-events.update` and `handle-message`) end with
//! `runtime::end_of_call`, which publishes the catalog when the call
//! changed it.

use torchsnap_gadget_ui::Effect;

use crate::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::exports::torchsnap::gadget::search as wit_search;
use crate::runtime::{self, Entry};
use crate::torchsnap::gadget::tree as wit_tree;
use crate::wit_ui_types::Effect as WitEffect;
use crate::{Gadget, GadgetEvent, data, effects, executor, search};

pub fn enable<G: Gadget>() -> Result<(), String> {
    runtime::start::<G>()?;
    // The tasks of `start` run now, so what they ask of the host is ready
    // for the first `update`.
    let driven = runtime::drive::<G>();
    runtime::hold(driven.effects);
    runtime::end_of_call::<G>();
    Ok(())
}

pub fn disable<G: Gadget>() {
    runtime::stop();
}

pub fn search<G: Gadget>(
    query: String,
    matched_prefix: Option<String>,
) -> wit_search::SearchResponse {
    let Ok(done) = runtime::search::<G>(&query, matched_prefix.as_deref()) else {
        return search::nothing();
    };
    // Tasks the search started run to their first wait before the answer
    // leaves. What they ask of the host waits for the next `update`, and
    // so does a task still ready after the round bound: the answer tells
    // the host to call it.
    let driven = runtime::drive::<G>();
    // Effects that wait for the next `update` need a call to leave in.
    let calls_again = driven.more || !driven.effects.is_empty();
    runtime::hold(driven.effects);
    // A task the search started may have changed the gadget's value.
    runtime::end_of_call::<G>();
    let (mut response, errors) = search::encode_response(done.value);
    search::log_dropped_entries(&errors);
    if calls_again {
        response.props.push(wit_tree::Prop {
            name: "wake-gadget".to_owned(),
            value: wit_tree::Value::Flag(true),
        });
    }
    response
}

/// Run the action behind `command`. A `show_message` in the answer is the
/// action's failure: the host shows what `execute` fails with, and has no
/// line yet for a message of its own. The other effects of such an answer
/// are dropped, since a failed action returns no effects.
pub fn execute<G: Gadget>(command: String) -> Result<Vec<WitEffect>, String> {
    let message =
        data::decode::<G::Msg>(&command).map_err(|error| format!("command decode: {error}"))?;
    let done = runtime::dispatch_untasked::<G>(Entry::Result, GadgetEvent::Msg(message))
        .map_err(|why| why.to_string())?;
    let effects = effects::effects_without_tasks(done.value);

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
    let done = runtime::dispatch_untasked::<G>(Entry::Shortcut, GadgetEvent::Shortcut(id))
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
    if let Ok(done) =
        runtime::dispatch_untasked::<G>(Entry::Setting, GadgetEvent::Setting { key, value })
    {
        effects::effects_without_tasks(done.value);
    }
}

pub fn run_task<G: Gadget>(task_id: String) -> Result<(), String> {
    runtime::dispatch_untasked::<G>(Entry::Scheduled, GadgetEvent::Scheduled(task_id))
        .map(|done| {
            effects::effects_without_tasks(done.value);
        })
        .map_err(|why| why.to_string())
}

pub fn handle_message<G: Gadget>(method: String, payload: String) -> Result<String, String> {
    let answer = runtime::message::<G>(&method, &payload);
    runtime::end_of_call::<G>();
    answer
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
    if events.is_empty() {
        absorb(&mut effects, &mut more, runtime::drive::<G>());
    }
    for event in events {
        let failed = match event {
            wit_events::GadgetEvent::Completed(request) => {
                executor::deliver(request);
                None
            }
            event => match decode_event::<G>(event) {
                Ok(Some((entry, event))) => {
                    if alone && is_direct(entry) && !effects.is_empty() {
                        // The host judges everything a direct event answers
                        // with as that event's own: a held `show-message`
                        // would be an action's failure, a held `dismiss`
                        // would close the launcher under the action's stamp.
                        // The held effects wait for a call that has no such
                        // owner, and the answer asks to be called again.
                        runtime::hold(std::mem::take(&mut effects));
                        more = true;
                    }
                    match events_effects::<G>(entry, event) {
                        Ok(kept) => {
                            effects.extend(kept);
                            None
                        }
                        // The call has written its own warn.
                        Err(why) => Some(why.to_string()),
                    }
                }
                Ok(None) => None,
                Err(why) => Some(why),
            },
        };
        // A direct event runs alone, and its caller is told. In a batch
        // the one event is the loss and the rest still run. The effects
        // already taken wait for the next update.
        match failed {
            Some(why) if alone => {
                runtime::hold(effects);
                runtime::end_of_call::<G>();
                return Err(why);
            }
            Some(why) => crate::warn!("Dropped an event of the update: {why}"),
            None => {}
        }
        absorb(&mut effects, &mut more, runtime::drive::<G>());
    }
    let subscriptions = runtime::subscriptions::<G>()
        .map(effects::encode_subscriptions)
        .unwrap_or_default();
    // One publish for the whole batch, however many of its events
    // changed the catalog.
    runtime::end_of_call::<G>();
    Ok(wit_events::GadgetUpdate {
        effects: effects::encode_effects(effects),
        subscriptions,
        wake: Vec::new(),
        wake_gadget: more,
        props: Vec::new(),
    })
}

/// Whether the user's own interaction ran the event, so that the host
/// answers it directly and judges its effects under that interaction.
fn is_direct(entry: Entry) -> bool {
    matches!(
        entry,
        Entry::Result | Entry::Shortcut | Entry::SettingsAction
    )
}

/// Add what one drive of the executor produced to the update's answer.
fn absorb(effects: &mut Vec<Effect>, more: &mut bool, driven: runtime::Driven) {
    *more |= driven.more;
    effects.extend(driven.effects);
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
fn events_effects<G: Gadget>(
    entry: Entry,
    event: GadgetEvent<G::Msg>,
) -> Result<Vec<Effect>, runtime::Unavailable> {
    let done = runtime::dispatch::<G>(entry, event)?;
    let effects = done.value.into_effects();
    if entry == Entry::SettingsAction {
        return Ok(one_failure(effects));
    }
    Ok(effects)
}

/// What the page shows when the message of a failed settings action is
/// blank, so it never shows an error without a text.
const BLANK_FAILURE: &str = "The settings action failed";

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
