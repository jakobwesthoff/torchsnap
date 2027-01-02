// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Judging the effects of a call
//
// A gadget answers its calls with effects, and the host
// honours the ones that mean something where the call came
// from and drops the rest. The table is
// `Effect::allowed_from`.
//
// The SDK asks the same table per event in the guest, for
// the reason written at its `gate`. The host judges again,
// per call at gadget scope, as a guest cannot be trusted.
// =========================================================

use torchsnap_base::console::{Log, urls_without_secrets};
use torchsnap_gadget_services::host_api::views::UpdateEntry;
use torchsnap_gadget_ui::{CallOrigin, Effect};

/// What the host does with the effects of one call.
#[derive(Debug, Default, PartialEq)]
pub struct Judged {
    /// The effects to act on, in the order the gadget gave them.
    pub honoured: Vec<Effect>,
    pub dropped: Dropped,
}

/// Judges the effects of a call by [`Effect::allowed_from`].
pub fn judge(origin: CallOrigin, effects: Vec<Effect>) -> Judged {
    let mut judged = Judged::default();
    for effect in effects {
        if effect.allowed_from(origin) {
            judged.honoured.push(effect);
        } else {
            judged.dropped.add(&effect);
        }
    }
    judged
}

/// The effects of one call the host does not act on: each kind with its
/// count, in order of first appearance.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dropped(Vec<DroppedKind>);

#[derive(Debug, Clone, PartialEq)]
struct DroppedKind {
    name: &'static str,
    count: usize,
    /// What the first `fail` said. The record is the only place left
    /// for it.
    text: Option<String>,
}

/// Why an effect is dropped that the table does not honour.
pub const NO_MEANING: &str = "they have no meaning there";

impl Dropped {
    /// Counts one more dropped effect.
    pub fn add(&mut self, effect: &Effect) {
        let name = effect.name();
        match self.0.iter_mut().find(|kind| kind.name == name) {
            Some(kind) => kind.count += 1,
            None => self.0.push(DroppedKind {
                name,
                count: 1,
                text: match effect {
                    Effect::Fail(text) => Some(text.clone()),
                    _ => None,
                },
            }),
        }
    }

    /// The messages among `effects`, for a call whose other effects are
    /// dropped without a record.
    pub(crate) fn messages_of(effects: &[Effect]) -> Self {
        let mut dropped = Self::default();
        for effect in effects {
            if matches!(effect, Effect::Fail(_)) {
                dropped.add(effect);
            }
        }
        dropped
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The kinds dropped, in order of first appearance.
    pub(crate) fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.iter().map(|kind| kind.name)
    }

    /// What the first dropped `fail` said, as a record may hold it.
    pub(crate) fn text(&self) -> Option<String> {
        self.0
            .iter()
            .find_map(|kind| kind.text.as_deref())
            .map(urls_without_secrets)
    }

    /// Writes one warn per kind, so that thousands of effects don't fill
    /// the console. `call` names the call, such as "a background call".
    pub fn record(&self, console: &Log, call: &str, why: &str) {
        for DroppedKind { name, count, text } in &self.0 {
            match text.as_deref().map(urls_without_secrets) {
                Some(text) => torchsnap_base::record!(
                    console,
                    Warn,
                    "gadget.effect",
                    effect = *name,
                    count = *count as u64,
                    text = text.clone();
                    "Dropped the {name} effect of {call}, {count} in all: {why}. It said: {text}"
                ),
                None => torchsnap_base::record!(
                    console,
                    Warn,
                    "gadget.effect",
                    effect = *name,
                    count = *count as u64;
                    "Dropped the {name} effect of {call}, {count} in all: {why}"
                ),
            }
        }
    }
}

/// Judges the effects of a background call. `stamped` is whether the call
/// descends from a user event that is still recent: then a `dismiss` or a
/// `fail` is the answer to what the user just did. Without it only
/// the effects that concern the gadget itself count.
pub(crate) fn judge_background(stamped: bool, effects: Vec<Effect>) -> Judged {
    let origin = if stamped {
        CallOrigin::StampedTask
    } else {
        CallOrigin::Background
    };
    judge(origin, effects)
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
pub(crate) struct ViewCall {
    /// Where the session of the call is shown.
    pub surface: torchsnap_gadget_ui::Surface,
    pub entry: UpdateEntry,
    /// The call's batch held an event of the user's.
    pub stamped: bool,
    pub answers_input: bool,
    /// The host refused the tree the call sent.
    pub refused: bool,
}

impl ViewCall {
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

    /// The origin the call's effects are judged by.
    fn origin(self) -> CallOrigin {
        // A settings page has no query to answer, no list to select in and
        // no launcher to close or dismiss: what it can show is a message.
        if self.surface == torchsnap_gadget_ui::Surface::Settings {
            return CallOrigin::ViewMessageOnly;
        }
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) if self.answers_input => {
                CallOrigin::ViewAnswering
            }
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) => CallOrigin::ViewUserEvent,
            (UpdateEntry::Rebuild, _) | (UpdateEntry::OpenUser, false) => {
                CallOrigin::ViewMessageOnly
            }
            (UpdateEntry::Update, false) => CallOrigin::ViewUnstampedUpdate,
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
pub(crate) fn judge_view_effects(kind: ViewCall, effects: Vec<Effect>) -> JudgedEffects {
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
            _ => effect.allowed_from(kind.origin()),
        };
        if honoured {
            judged.ui.push(effect);
        } else {
            judged.dropped.add(&effect);
        }
    }
    judged
}

#[cfg(test)]
#[path = "judge_tests.rs"]
mod tests;
