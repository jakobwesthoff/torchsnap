// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Judging the effects of a call
//
// A gadget answers its calls with effects, and the host
// honours the ones that mean something where the call came
// from and drops the rest. The table is
// `Effect::honoured_in`.
//
// The SDK asks the same table per event in the guest, for
// the reason written at its `gate`. The host judges again,
// per call at gadget scope, as a guest cannot be trusted.
// =========================================================

use torchsnap_base::console::Log;
use torchsnap_gadget_services::host_api::views::UpdateEntry;
use torchsnap_gadget_ui::{Effect, Standing};

/// What the host does with the effects of one call.
#[derive(Debug, Default, PartialEq)]
pub struct Judged {
    /// The effects to act on, in the order the gadget gave them.
    pub honoured: Vec<Effect>,
    pub dropped: Dropped,
}

/// Judges the effects of a call by [`Effect::honoured_in`].
pub fn judge(standing: Standing, effects: Vec<Effect>) -> Judged {
    let mut judged = Judged::default();
    for effect in effects {
        if effect.honoured_in(standing) {
            judged.honoured.push(effect);
        } else {
            judged.dropped.add(effect.name());
        }
    }
    judged
}

/// The effects of one call the host does not act on: each kind with its
/// count, in order of first appearance.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dropped(Vec<(&'static str, usize)>);

/// Why an effect is dropped that the table does not honour.
pub const NO_MEANING: &str = "they have no meaning there";

impl Dropped {
    /// Counts one more dropped effect of kind `name`.
    pub fn add(&mut self, name: &'static str) {
        match self.0.iter_mut().find(|(known, _)| *known == name) {
            Some((_, count)) => *count += 1,
            None => self.0.push((name, 1)),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The kinds dropped, in order of first appearance.
    pub(crate) fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.iter().map(|(name, _)| *name)
    }

    /// Writes one warn per kind, so that thousands of effects don't fill
    /// the console. `call` names the call, such as "a background call".
    pub fn record(&self, console: &Log, call: &str, why: &str) {
        for (name, count) in &self.0 {
            torchsnap_base::record!(
                console,
                Warn,
                "gadget.effect",
                effect = *name,
                count = *count as u64;
                "Dropped the {name} effect of {call}, {count} in all: {why}"
            );
        }
    }
}

/// What the host does with the effects a settings page action answered.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JudgedAction {
    /// The text of the first `show-message`: the action's failure.
    pub(crate) message: Option<String>,
    /// The effects that concern the gadget as a whole, in the order the
    /// gadget gave them.
    pub(crate) honoured: Vec<Effect>,
    pub(crate) dropped: Dropped,
}

/// Judges the effects of a settings page action. The user is in Settings,
/// so the first `show-message` is the action's failure and `open-settings`
/// has nothing left to open. A further message is dropped like the effects
/// the table does not honour.
pub(crate) fn judge_settings_action(effects: Vec<Effect>) -> JudgedAction {
    let Judged {
        honoured,
        mut dropped,
    } = judge(Standing::SettingsAction, effects);
    let mut judged = JudgedAction::default();
    for effect in honoured {
        match effect {
            Effect::ShowMessage(text) if judged.message.is_none() => {
                judged.message = Some(text);
            }
            Effect::ShowMessage(_) => dropped.add("show-message"),
            Effect::OpenSettings => {}
            other => judged.honoured.push(other),
        }
    }
    judged.dropped = dropped;
    judged
}

/// Judges the effects of a background call. `stamped` is whether the call
/// descends from a user event that is still recent: then a `dismiss` or a
/// `show-message` is the answer to what the user just did. Without it only
/// the effects that concern the gadget itself count.
pub(crate) fn judge_background(stamped: bool, effects: Vec<Effect>) -> Judged {
    let standing = if stamped {
        Standing::StampedTask
    } else {
        Standing::Background
    };
    judge(standing, effects)
}

/// What the host does with the effects of one view call.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JudgedEffects {
    /// For the launcher, in order.
    pub ui: Vec<Effect>,
    /// Gadget-wide effects a `to_gadget` asked for, which the host carries
    /// out as it does a background call's.
    pub gadget: Vec<Effect>,
    pub dropped: Dropped,
}

/// What a view call was, for the effects it may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CallKind {
    /// Where the session of the call is shown.
    pub surface: torchsnap_gadget_ui::Surface,
    pub entry: UpdateEntry,
    /// The call's batch held an event of the user's.
    pub stamped: bool,
    pub answers_input: bool,
    /// The host refused the tree the call sent.
    pub refused: bool,
}

impl CallKind {
    /// How the console names the call.
    pub fn name(self) -> &'static str {
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser, true) => "open",
            (UpdateEntry::OpenUser, false) => "open without a user event",
            (UpdateEntry::Rebuild, _) => "rebuild",
            (UpdateEntry::Update, true) => "update with a user event",
            (UpdateEntry::Update, false) => "update without a user event",
        }
    }

    /// The standing the call's effects are judged by.
    fn standing(self) -> Standing {
        // A settings page has no query to answer, no list to select in and
        // no launcher to close or dismiss: what it can show is a message.
        if self.surface == torchsnap_gadget_ui::Surface::Settings {
            return Standing::ViewMessageOnly;
        }
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) if self.answers_input => {
                Standing::ViewAnswering
            }
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) => Standing::ViewUserEvent,
            (UpdateEntry::Rebuild, _) | (UpdateEntry::OpenUser, false) => Standing::ViewMessageOnly,
            (UpdateEntry::Update, false) => Standing::ViewUnstampedUpdate,
        }
    }
}

/// Judge the effects of a view call by what the call was. The user's open
/// and a call with a user event may ask for every effect of the view's
/// own UI, opening Settings only when the call answers what the user typed
/// or ran. A rebuild and an open without the user's stamp may only show a
/// message, and a call without a user event may only show a message or go
/// back. `rerun-query`, `report-problem` and `clear-problem` pass from
/// every call, as they do at gadget scope. A refused tree's `set-query` and
/// `select` point into a tree the launcher never shows, so they go.
pub(crate) fn judge_view_effects(kind: CallKind, effects: Vec<Effect>) -> JudgedEffects {
    let mut judged = JudgedEffects::default();
    for effect in effects {
        if matches!(
            effect,
            Effect::RerunQuery | Effect::ReportProblem(_) | Effect::ClearProblem
        ) {
            judged.gadget.push(effect);
            continue;
        }
        let honoured = match &effect {
            Effect::SetQuery(_) | Effect::Select(_) if kind.refused => false,
            _ => effect.honoured_in(kind.standing()),
        };
        if honoured {
            judged.ui.push(effect);
        } else {
            judged.dropped.add(effect.name());
        }
    }
    judged
}

#[cfg(test)]
#[path = "judge_tests.rs"]
mod tests;
