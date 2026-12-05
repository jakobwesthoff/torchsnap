// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One function per export of the WIT world, generic over the gadget.
//!
//! `define_gadget!` wires each generated guest trait to these. They turn
//! what the host sends (strings, WIT records) into the gadget's own types,
//! call the typed core in [`crate::runtime`] and turn the answer back.
//!
//! The entry points that can change the gadget's value (`enable`,
//! `query.answer` and `gadget-events.update`) end with `runtime::end_of_call`,
//! which publishes the catalog when the call changed it.

use torchsnap_gadget_ui::Effect;

use crate::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::exports::torchsnap::gadget::query as wit_query;
use crate::runtime::{self, Entry};
use crate::{Gadget, GadgetEvent, QueryRequest, StatsRequest, data, effects, executor, query};

pub fn enable<G: Gadget>() -> Result<(), String> {
    runtime::start::<G>()?;
    // The tasks of `start` run now, so what they ask of the host is ready
    // for the first `update`.
    let driven = runtime::drive::<G>();
    runtime::hold(driven.effects);
    runtime::end_of_call::<G>();
    Ok(())
}

/// A host request as the tests of the SDK build it.
#[cfg(test)]
pub(crate) fn wire_request(query: &str, prefix: Option<&str>) -> wit_query::QueryRequest {
    wit_query::QueryRequest {
        query: query.to_owned(),
        matched_prefix: prefix.map(str::to_owned),
        props: Vec::new(),
    }
}

/// An update request as the tests of the SDK build it.
#[cfg(test)]
pub(crate) fn wire_update(events: Vec<wit_events::GadgetEvent>) -> wit_events::UpdateRequest {
    wit_events::UpdateRequest {
        events,
        props: Vec::new(),
    }
}

/// A stats request as the tests of the SDK build it.
#[cfg(test)]
pub(crate) fn wire_stats(item: impl Into<String>) -> wit_events::StatsRequest {
    wit_events::StatsRequest {
        item: item.into(),
        props: Vec::new(),
    }
}

pub fn disable<G: Gadget>() {
    runtime::stop();
}

pub fn query<G: Gadget>(request: wit_query::QueryRequest) -> wit_query::QueryResponse {
    let request = QueryRequest::from_wit(request);
    let Ok(done) = runtime::query::<G>(&request) else {
        return query::nothing();
    };
    // Tasks the search started run to their first wait before the answer
    // leaves. What they ask of the host waits for the next `update`, and
    // so does a task still ready after the round bound: the answer tells
    // the host to call it.
    let driven = runtime::drive::<G>();
    // Effects that wait for the next `update` need a call to leave in, and so
    // do the sessions whose tasks a task of the search woke.
    let calls_again = driven.more
        || !driven.effects.is_empty()
        || !executor::woken(executor::Owner::Gadget).0.is_empty();
    runtime::hold(driven.effects);
    // A task the search started may have changed the gadget's value.
    runtime::end_of_call::<G>();
    let (mut response, errors) = query::encode_response(done.value);
    query::log_dropped_entries(&errors);
    response.wake_gadget = calls_again;
    response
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

pub fn describe<G: Gadget>() -> wit_query::QueryInfo {
    wit_query::QueryInfo {
        prefixes: G::PREFIXES
            .iter()
            .map(|prefix| (*prefix).to_owned())
            .collect(),
        props: Vec::new(),
    }
}

pub fn gadget_events_stats<G: Gadget>(
    request: wit_events::StatsRequest,
) -> Result<crate::wit_tree::Tree, String> {
    let reply = runtime::stats::<G>(&StatsRequest::from_wit(request))?;
    Ok(crate::tree::to_wit(reply.into_tree()))
}

pub fn gadget_events_update<G: Gadget>(
    request: wit_events::UpdateRequest,
) -> Result<wit_events::GadgetUpdate, String> {
    // The request's props are room for what later versions add.
    let events = request.events;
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
        wake: executor::woken(executor::Owner::Gadget).0,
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
fn absorb(effects: &mut Vec<Vec<Effect>>, more: &mut bool, driven: runtime::Driven) {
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
                GadgetEvent::SettingChanged {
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
) -> Result<Vec<Vec<Effect>>, runtime::Unavailable> {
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
/// with a warn record. A command the host drops whole (it holds an
/// extension the host does not know) has no message to show, so it leaves
/// the count alone and stays as it is.
fn one_failure(commands: Vec<Vec<Effect>>) -> Vec<Vec<Effect>> {
    let mut seen = false;
    commands
        .into_iter()
        .map(|effects| {
            if effects
                .iter()
                .any(|effect| effect.required_extension().is_some())
            {
                effects
            } else {
                one_failure_in(effects, &mut seen)
            }
        })
        .filter(|effects| !effects.is_empty())
        .collect()
}

fn one_failure_in(effects: Vec<Effect>, seen: &mut bool) -> Vec<Effect> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::ShowMessage(_) if *seen => {
                crate::warn!(
                    effect = "show-message";
                    "Dropped the show-message effect: a settings action shows one message, and the first one counts"
                );
                None
            }
            Effect::ShowMessage(text) => {
                *seen = true;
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
