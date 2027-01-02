// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What the host does with effects
//
// Every effect the host acts on passes through here: those
// of a call the user started, which ends in
// `EffectHandler::finish` with one answer, and those the
// runtime let through for a background call or a view.
// =========================================================

use crate::GadgetHost;
use std::sync::Arc;

use torchsnap_base::console::{Log, OpId, urls_without_secrets};
use torchsnap_gadget_manifest::{GadgetId, ItemId};
use torchsnap_gadget_runtime::dropped_effects::{NO_MEANING, record_dropped};
use torchsnap_gadget_services::host_api::commands::types::{
    ActionAnswer, ActionOutcome, Effect, ResultSource,
};
use torchsnap_gadget_services::host_api::gadget_contract::{GadgetEffectSink, GadgetMessage};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatusStore, clean_problem_text};
use torchsnap_gadget_services::host_api::host::{LauncherRequest, ShellServices};
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_ui::CallOrigin;
use torchsnap_ui_kit::Slot;

use crate::search::RefreshHub;

/// Why not every effect a call of the user may ask for is carried out.
const ONE_ANSWER: &str = "the answer is the first view or else the first message, and no \
     message when the launcher closes";

/// A call into a gadget that the user started with one key press or click.
#[derive(Debug, Clone, Copy)]
pub(crate) enum UserCall<'a> {
    /// The action in `slot` of the result row `item`.
    Entry { item: &'a ItemId, slot: Slot },
    /// The action in `slot` of the inline view `key`.
    InlineView { key: &'a str, slot: Slot },
    /// The global shortcut with this id.
    Shortcut(&'a str),
    /// The action item with this name on the gadget's settings page.
    SettingsAction(&'a str),
}

impl UserCall<'_> {
    /// Where the call comes from, which decides the effects it may ask for.
    fn origin(self) -> CallOrigin {
        match self {
            Self::Entry { .. } | Self::InlineView { .. } => CallOrigin::ResultAction,
            Self::Shortcut(_) => CallOrigin::Shortcut,
            Self::SettingsAction(_) => CallOrigin::SettingsAction,
        }
    }

    /// How the records of dropped effects name the call.
    fn name(self) -> &'static str {
        match self {
            Self::Entry { .. } | Self::InlineView { .. } => "a result action",
            Self::Shortcut(_) => "a shortcut",
            Self::SettingsAction(_) => "a settings action",
        }
    }

    /// The failure of a call whose gadget showed a blank message.
    fn failure_without_a_reason(self) -> &'static str {
        match self {
            // The launcher and the log put this after what failed.
            Self::Entry { .. } | Self::InlineView { .. } | Self::Shortcut(_) => {
                "The gadget did not say why"
            }
            // The page shows the text alone.
            Self::SettingsAction(_) => "The settings action failed",
        }
    }

    /// Writes what the user asked for and why it failed. The id of an entry
    /// can be the address it opens, and a reason can name one.
    fn record_failure(self, console: &Log, error: &anyhow::Error) {
        let reason = urls_without_secrets(&format!("{error:#}"));
        match self {
            Self::Entry { item, slot } => {
                let entry = urls_without_secrets(item.as_str());
                torchsnap_base::record!(
                    console,
                    Warn,
                    "gadget.execute",
                    entry = entry.clone(),
                    slot = format!("{slot:?}"),
                    reason = reason.clone();
                    "Could not run the entry {entry}: {reason}"
                );
            }
            Self::InlineView { key, slot } => {
                let key = urls_without_secrets(key);
                torchsnap_base::record!(
                    console,
                    Warn,
                    "gadget.execute",
                    entry = key.clone(),
                    slot = format!("{slot:?}"),
                    reason = reason.clone();
                    "Could not run an action of the inline view {key}: {reason}"
                );
            }
            Self::Shortcut(shortcut) => torchsnap_base::record!(
                console,
                Warn,
                "gadget.shortcut",
                shortcut = shortcut,
                reason = reason.clone();
                "Could not run the shortcut {shortcut}: {reason}"
            ),
            Self::SettingsAction(item) => torchsnap_base::record!(
                console,
                Warn,
                "gadget.settings_action",
                item = item,
                reason = reason.clone();
                "Could not run the settings action {item}: {reason}"
            ),
        }
    }
}

/// Does what the effects of a gadget's calls ask for.
pub(crate) struct EffectHandler {
    pub(crate) shell: Arc<dyn ShellServices>,
    status: Arc<GadgetStatusStore>,
    refresh: Arc<RefreshHub>,
    pub(crate) console: Log,
}

impl EffectHandler {
    /// Puts the problem on the gadget's card in Settings. They show it on one
    /// line, so it is cleaned of characters that do not belong in one and cut
    /// to length.
    fn report_problem(&self, id: &GadgetId, text: &str) {
        self.status.set_problem(id, Some(clean_problem_text(text)));
    }

    /// Asks the gadget again for the query on screen.
    fn rerun_query(&self, id: &GadgetId) {
        self.refresh.ask(&ResultSource::Gadget { id: id.clone() });
    }

    /// The console of the call with operation `op`, about gadget `id`.
    fn console_of(&self, id: &GadgetId, op: Option<OpId>) -> Log {
        self.console.with_op(op).for_gadget(id.as_str())
    }

    /// The one end of every call in [`UserCall`]: carries out what the gadget
    /// asked for and says what is left for the caller. A failure is the `Err`,
    /// and it is recorded here, so a caller only shows it.
    pub(crate) fn finish(
        &self,
        id: &GadgetId,
        call: UserCall<'_>,
        outcome: anyhow::Result<ActionOutcome>,
    ) -> anyhow::Result<ActionAnswer> {
        let op = outcome.as_ref().ok().and_then(|outcome| outcome.op);
        let answer = outcome.and_then(|outcome| self.carry_out(id, call, outcome));
        if let Err(error) = &answer {
            call.record_failure(&self.console_of(id, op), error);
        }
        answer
    }

    /// Carries out the effects of `call` and answers with the first view,
    /// with the first message as the failure, or with whether the launcher
    /// closes or stays.
    fn carry_out(
        &self,
        id: &GadgetId,
        call: UserCall<'_>,
        outcome: ActionOutcome,
    ) -> anyhow::Result<ActionAnswer> {
        let console = self.console_of(id, outcome.op);
        let (allowed, dropped): (Vec<_>, Vec<_>) = outcome
            .effects
            .into_iter()
            .partition(|effect| effect.allowed_from(call.origin()));
        record_dropped(&console, call.name(), NO_MEANING, &dropped);

        let (mut view, mut messages, mut closes) = (None, Vec::new(), false);
        let mut surplus = Vec::new();
        for effect in allowed {
            match effect {
                Effect::ReportProblem(text) => self.report_problem(id, &text),
                Effect::ClearProblem => self.status.set_problem(id, None),
                Effect::RerunQuery => self.rerun_query(id),
                Effect::OpenView(request) if view.is_none() => view = Some(request),
                Effect::Fail(text) => messages.push(text),
                Effect::Dismiss => closes = true,
                // The user is in Settings already.
                Effect::OpenSettings if matches!(call, UserCall::SettingsAction(_)) => {}
                // Settings sections are keyed by gadget id. Opening
                // Settings hides the launcher.
                Effect::OpenSettings => {
                    self.shell.show_settings(Some(id));
                    closes = true;
                }
                Effect::OpenView(_)
                | Effect::CloseView
                | Effect::SetQuery(_)
                | Effect::Select(_)
                | Effect::Extension { .. } => surplus.push(effect),
            }
        }
        let mut messages = messages.into_iter();
        // No footer is left to show a message in once the launcher closes or
        // opens a view.
        let message = if closes || view.is_some() {
            None
        } else {
            messages.next()
        };
        surplus.extend(messages.map(Effect::Fail));
        record_dropped(&console, call.name(), ONE_ANSWER, &surplus);

        // A view wins over a dismiss, which would hide it.
        match (view, message) {
            (Some(request), _) => Ok(ActionAnswer::OpenView(request)),
            (None, Some(text)) if text.trim().is_empty() => {
                Err(GadgetMessage(call.failure_without_a_reason().to_owned()).into())
            }
            (None, Some(text)) => Err(GadgetMessage(text).into()),
            (None, None) if closes => Ok(ActionAnswer::Dismiss),
            (None, None) => Ok(ActionAnswer::KeepOpen),
        }
    }
}

/// The effects of the gadgets' background calls and views that the runtime
/// let through.
impl GadgetEffectSink for EffectHandler {
    /// Carries out what concerns the gadget as a whole and hands the launcher
    /// what the call asks of it. Without the stamp of an interaction there is
    /// nothing a `dismiss` or a `fail` could answer.
    fn apply(&self, gadget_id: &GadgetId, stamp: Option<UserStamp>, effects: Vec<Effect>) {
        let (mut requests, mut dropped) = (Vec::new(), Vec::new());
        for effect in effects {
            match effect {
                Effect::ReportProblem(text) => self.report_problem(gadget_id, &text),
                Effect::ClearProblem => self.status.set_problem(gadget_id, None),
                Effect::RerunQuery => self.rerun_query(gadget_id),
                Effect::Dismiss if stamp.is_some() => requests.push(LauncherRequest::Dismiss),
                Effect::Fail(text) if stamp.is_some() => {
                    requests.push(LauncherRequest::Fail(text));
                }
                Effect::Dismiss
                | Effect::Fail(_)
                | Effect::CloseView
                | Effect::OpenView(_)
                | Effect::OpenSettings
                | Effect::SetQuery(_)
                | Effect::Select(_)
                | Effect::Extension { .. } => dropped.push(effect),
            }
        }
        let console = self.console_of(gadget_id, None);
        record_dropped(&console, "a background call", NO_MEANING, &dropped);
        if let Some(stamp) = stamp
            && !requests.is_empty()
        {
            self.shell.ask_launcher(gadget_id, stamp, requests);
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
