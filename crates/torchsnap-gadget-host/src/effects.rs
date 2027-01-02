// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What the host does with effects
//
// Every effect the host acts on passes through here: those
// of a result action, which the launcher then gets as one
// answer, those of a shortcut, and those the runtime honoured
// for a background call or a view.
// =========================================================

use crate::GadgetHost;
use std::sync::Arc;

use torchsnap_base::console::{Log, OpId};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_runtime::judge::{Dropped, Judged, NO_MEANING, judge};
use torchsnap_gadget_services::host_api::commands::types::{
    ActionAnswer, ActionOutcome, Effect, ResultSource,
};
use torchsnap_gadget_services::host_api::gadget_contract::{GadgetEffectSink, GadgetMessage};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatusStore, clean_problem_text};
use torchsnap_gadget_services::host_api::host::ShellServices;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_ui::Standing;

use crate::search::RefreshHub;

/// Why the launcher does not get every effect the table honours for a
/// result action: its answer is one thing.
const LAUNCHER_DOES_ONE_THING: &str = "the launcher opens the first view or shows the first \
     message, and shows none when it closes or opens a view";

/// The failure of an action whose gadget showed a blank message.
const NO_REASON: &str = "The gadget did not say why";

/// Does what the effects of a gadget's calls ask for.
pub(crate) struct EffectHandler {
    pub(crate) shell: Arc<dyn ShellServices>,
    status: Arc<GadgetStatusStore>,
    refresh: Arc<RefreshHub>,
    pub(crate) console: Log,
}

impl EffectHandler {
    /// Carries out an effect that concerns the gadget as a whole and gives
    /// back any other.
    fn gadget_wide(&self, id: &GadgetId, effect: Effect) -> Option<Effect> {
        match effect {
            // Settings shows the text on one line, so it is cleaned of
            // characters that do not belong in one and cut to length.
            Effect::ReportProblem(text) => {
                self.status.set_problem(id, Some(clean_problem_text(&text)))
            }
            Effect::ClearProblem => self.status.set_problem(id, None),
            Effect::RerunQuery => self.refresh.ask(&ResultSource::Gadget { id: id.clone() }),
            other => return Some(other),
        }
        None
    }

    /// The console of the call with operation `op`, about gadget `id`.
    fn console_of(&self, id: &GadgetId, op: Option<OpId>) -> Log {
        self.console.with_op(op).for_gadget(id.as_str())
    }

    /// Carries out what a result action asked for and says what is left
    /// for the launcher: it opens a view, closes or stays. A message is the
    /// action's failure, and so the `Err`.
    pub(crate) fn answer_action(
        &self,
        id: &GadgetId,
        outcome: ActionOutcome,
    ) -> anyhow::Result<ActionAnswer> {
        let console = self.console_of(id, outcome.op);
        let Judged { honoured, dropped } = judge(Standing::ResultAction, outcome.effects);
        dropped.record(&console, "a result action", NO_MEANING);

        let (mut view, mut message, mut closes) = (None, None, false);
        let mut surplus = Dropped::default();
        for effect in honoured {
            let Some(effect) = self.gadget_wide(id, effect) else {
                continue;
            };
            match effect {
                Effect::OpenView(request) if view.is_none() => view = Some(request),
                Effect::ShowMessage(text) if message.is_none() => message = Some(text),
                Effect::Dismiss => closes = true,
                // Settings sections are keyed by gadget id. Opening
                // Settings hides the launcher.
                Effect::OpenSettings => {
                    self.shell.show_settings(Some(id));
                    closes = true;
                }
                other => surplus.add(other.name()),
            }
        }
        // No footer is left to show the message in.
        if (closes || view.is_some()) && message.take().is_some() {
            surplus.add("show-message");
        }
        surplus.record(&console, "a result action", LAUNCHER_DOES_ONE_THING);

        // A view wins over a dismiss, which would hide it.
        match (view, message) {
            (Some(request), _) => Ok(ActionAnswer::OpenView(request)),
            (None, Some(text)) if text.trim().is_empty() => {
                Err(GadgetMessage(NO_REASON.to_owned()).into())
            }
            (None, Some(text)) => Err(GadgetMessage(text).into()),
            (None, None) if closes => Ok(ActionAnswer::Dismiss),
            (None, None) => Ok(ActionAnswer::KeepOpen),
        }
    }

    /// Carries out what a shortcut asked for. No launcher is open for one,
    /// so nothing is left to answer.
    pub(crate) fn run_shortcut(&self, id: &GadgetId, outcome: ActionOutcome) {
        let console = self.console_of(id, outcome.op);
        let Judged {
            honoured,
            mut dropped,
        } = judge(Standing::Shortcut, outcome.effects);
        for effect in honoured {
            let Some(effect) = self.gadget_wide(id, effect) else {
                continue;
            };
            match effect {
                Effect::OpenSettings => self.shell.show_settings(Some(id)),
                Effect::OpenView(request) => {
                    self.shell.show_launcher_with_gadget_view(id, request);
                }
                // The table honours nothing else at a shortcut, so nothing
                // reaches this arm.
                other => dropped.add(other.name()),
            }
        }
        dropped.record(&console, "a shortcut", NO_MEANING);
    }
}

/// The effects of the gadgets' background calls and views, which the
/// runtime has judged.
impl GadgetEffectSink for EffectHandler {
    /// A stamp that outlived [`UserStamp::TTL`] while the effects
    /// travelled is no stamp, and without a live stamp the launcher may
    /// neither be dismissed nor get a line: both would answer an
    /// interaction that is long over.
    fn apply(&self, gadget_id: &GadgetId, stamp: Option<UserStamp>, effects: Vec<Effect>) {
        let now = std::time::Instant::now();
        let stamp = stamp.filter(|stamp| stamp.is_alive(now));
        let mut for_launcher = Vec::new();
        for effect in effects {
            match self.gadget_wide(gadget_id, effect) {
                Some(effect @ (Effect::Dismiss | Effect::ShowMessage(_))) if stamp.is_none() => {
                    torchsnap_base::record!(
                        self.console.for_gadget(gadget_id.as_str()),
                        Debug,
                        "gadget.effect", effect = effect.name();
                        "Dropped the {} effect: the user did something since",
                        effect.name()
                    );
                }
                Some(other) => for_launcher.push(other),
                None => {}
            }
        }
        if !for_launcher.is_empty() {
            self.shell
                .apply_gadget_effects(gadget_id, stamp, for_launcher);
        }
    }

    fn catalog_changed(&self) {
        self.refresh.ask(&ResultSource::Catalog);
    }
}

impl GadgetHost {
    /// What carries out the effects of the gadgets' calls.
    pub(crate) fn effects(&self) -> EffectHandler {
        EffectHandler {
            shell: Arc::clone(&self.shell),
            status: Arc::clone(&self.status),
            refresh: Arc::clone(&self.refresh),
            console: self.console.clone(),
        }
    }
}

#[cfg(test)]
#[path = "effects_tests.rs"]
mod tests;
