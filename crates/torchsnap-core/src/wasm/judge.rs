// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Judging the effects of a background call
//
// A call that no user is waiting for (a timer tick, a setting
// change, a finished request, a scheduled task) still answers with
// effects. The host honours the ones that mean something without a
// caller and drops the rest. The SDK holds the same table on the
// guest side (`runtime::honoured`), but a guest cannot be trusted to
// apply it, so the host applies it again.
// =========================================================

use torchsnap_gadget_ui::Effect;

/// What the host does with the effects of one background call.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Judged {
    /// The effects to act on, in the order the gadget gave them.
    pub(crate) honoured: Vec<Effect>,
    /// How many effects of each kind were dropped, in order of first
    /// appearance. The caller writes one warn record per kind.
    pub(crate) dropped: Vec<(&'static str, usize)>,
}

/// What the host does with the effects a settings page action answered.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JudgedAction {
    /// The text of the first `show-message`: the action's failure.
    pub(crate) message: Option<String>,
    /// The effects that concern the gadget as a whole, in the order the
    /// gadget gave them.
    pub(crate) honoured: Vec<Effect>,
    /// How many effects of each kind were dropped, in order of first
    /// appearance. The caller writes one warn record per kind.
    pub(crate) dropped: Vec<(&'static str, usize)>,
}

/// Judges the effects of a settings page action. The user is in Settings,
/// so a `show-message` is the action's failure and `open-settings` has
/// nothing left to open. A problem report, its clearing and a request to
/// search again concern the gadget and are honoured as in a background
/// call. Everything
/// else, a second message included, is dropped.
pub(crate) fn judge_settings_action(effects: Vec<Effect>) -> JudgedAction {
    let mut judged = JudgedAction::default();
    for effect in effects {
        match effect {
            Effect::ShowMessage(text) if judged.message.is_none() => {
                judged.message = Some(text);
            }
            Effect::RerunQuery | Effect::ReportProblem(_) | Effect::ClearProblem => {
                judged.honoured.push(effect)
            }
            Effect::OpenSettings => {}
            other => note_dropped(&mut judged.dropped, other.name()),
        }
    }
    judged
}

/// Counts one more dropped effect of kind `name`.
fn note_dropped(dropped: &mut Vec<(&'static str, usize)>, name: &'static str) {
    match dropped.iter_mut().find(|(known, _)| *known == name) {
        Some((_, count)) => *count += 1,
        None => dropped.push((name, 1)),
    }
}

/// Judges the effects of a background call. `stamped` is whether the call
/// descends from a user event that is still recent: then a `dismiss` or a
/// `show-message` is the answer to what the user just did. Without it only
/// the effects that concern the gadget itself count. Everything that
/// needs a direct stamp, or that a gadget has no business doing at
/// gadget scope, is dropped.
pub(crate) fn judge_background(stamped: bool, effects: Vec<Effect>) -> Judged {
    let mut judged = Judged::default();
    for effect in effects {
        let honoured = match &effect {
            Effect::RerunQuery | Effect::ReportProblem(_) | Effect::ClearProblem => true,
            Effect::Dismiss | Effect::ShowMessage(_) => stamped,
            // `Effect` is non-exhaustive: a case added later is dropped until
            // this table names it.
            _ => false,
        };
        if honoured {
            judged.honoured.push(effect);
            continue;
        }
        note_dropped(&mut judged.dropped, effect.name());
    }
    judged
}

#[cfg(test)]
#[path = "judge_tests.rs"]
mod tests;
