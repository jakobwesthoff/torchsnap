// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The records of dropped effects
//
// A call may ask only for the effects that
// `Effect::allowed_from` names for its origin. The host leaves
// out the others, and the record written here is all that is
// left of them.
// =========================================================

use torchsnap_base::console::{Log, urls_without_secrets};
use torchsnap_gadget_ui::Effect;

/// Why an effect is dropped that its call may not ask for.
pub const NO_MEANING: &str = "they have no meaning there";

/// Writes one warn per kind of effect, so that thousands of effects don't
/// fill the console. The warn of a `fail` holds what the first one said.
/// `call` names the call, such as "a background call".
pub fn record_dropped(console: &Log, call: &str, why: &str, dropped: &[Effect]) {
    for (first, count) in by_kind(dropped) {
        let name = first.name();
        match first {
            Effect::Fail(text) => {
                let text = urls_without_secrets(text);
                torchsnap_base::record!(
                    console,
                    Warn,
                    "gadget.effect",
                    effect = name,
                    count = count,
                    text = text.clone();
                    "Dropped the {name} effect of {call}, {count} in all: {why}. It said: {text}"
                );
            }
            _ => torchsnap_base::record!(
                console,
                Warn,
                "gadget.effect",
                effect = name,
                count = count;
                "Dropped the {name} effect of {call}, {count} in all: {why}"
            ),
        }
    }
}

/// The first effect of each kind with the count of its kind, in order of
/// first appearance.
pub(crate) fn by_kind(effects: &[Effect]) -> Vec<(&Effect, u64)> {
    let mut kinds: Vec<(&Effect, u64)> = Vec::new();
    for effect in effects {
        match kinds
            .iter_mut()
            .find(|(first, _)| first.name() == effect.name())
        {
            Some((_, count)) => *count += 1,
            None => kinds.push((effect, 1)),
        }
    }
    kinds
}

/// The messages among `effects`, for a call whose other effects are dropped
/// without a record.
pub(crate) fn failures_of(effects: &[Effect]) -> Vec<Effect> {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Fail(_)))
        .cloned()
        .collect()
}

#[cfg(test)]
#[path = "dropped_effects_tests.rs"]
mod tests;
