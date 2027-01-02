// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running an action of a result row or of the inline view: what may keep
//! it from running, the job that runs it and what its answer does to the
//! launcher.

use gpui::{App, Context, Task, Window};
use torchsnap_base::settings::keys as setting_keys;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_ui_kit::Slot;

use super::view::same_row;
use super::{CHANGE_DELAY, FooterLine, Launcher, confirm, gadget_view, lifecycle, slots};
use crate::ports::launcher::{Action, ActionAnswer, InlineView, NothingRan, SourcedEntry};

/// What an action runs on: a row, or the inline view in the showing the
/// key press meant.
#[derive(Debug, Clone)]
pub(super) enum Address {
    Row {
        entry: EntryRef,
    },
    Inline {
        owner: GadgetId,
        key: String,
        serial: u64,
    },
}

/// A row or the inline view, as far as running one of its actions goes.
#[derive(Debug, Clone)]
pub(super) struct Runnable {
    pub(super) address: Address,
    /// What the footer names it by when its action fails.
    pub(super) title: String,
    pub(super) actions: Vec<Action>,
    /// The row as the user saw it, which a click carries from the frame
    /// that drew it.
    pub(super) shown: Option<SourcedEntry>,
}

impl Runnable {
    pub(super) fn row(entry: &SourcedEntry) -> Self {
        Self {
            address: Address::Row {
                entry: entry.entry_ref(),
            },
            title: entry.title.clone(),
            actions: entry.actions.clone(),
            shown: Some(entry.clone()),
        }
    }

    pub(super) fn inline(view: &InlineView) -> Self {
        Self {
            address: Address::Inline {
                owner: view.owner.clone(),
                key: view.key.clone(),
                serial: view.serial,
            },
            title: view.title.clone(),
            actions: view.actions.clone(),
            shown: None,
        }
    }
}

/// What became of running an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RunOutcome {
    /// The host's answer, or `NothingRan` from the launcher, when the row
    /// is gone or changed since it was drawn or the slot holds no action.
    Answered(ActionAnswer),
    /// The action failed, for the reason the footer names.
    Failed(String),
    /// The action is destructive, so a question opened in its place.
    AskedFirst,
    /// An earlier question still waits for its answer.
    ConfirmationWaits,
}

impl Launcher {
    pub(super) fn run_slot(&mut self, slot: Slot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.selected_runnable() else {
            return;
        };
        self.run_on_press(target, slot, window, cx);
    }

    /// Runs `slot` of `target` for a key or a click of the user. What
    /// changed just now runs nothing, as the press was meant for what stood
    /// there before. The footer then asks to press again.
    pub(super) fn run_on_press(
        &mut self,
        target: Runnable,
        slot: Slot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changed_just_now(&target, cx) {
            self.refuse_changed(cx);
            return;
        }
        self.run(target, slot, window, cx).detach();
    }

    /// Whether `target` changed under the selection less than
    /// [`CHANGE_DELAY`] ago, without the user typing or moving the selection
    /// since: a row by a refresh, also one that took the selected inline
    /// view away, and the inline view by a refresh.
    fn changed_just_now(&self, target: &Runnable, cx: &App) -> bool {
        let changed_at = match target.address {
            Address::Row { .. } => self.rows_changed_at,
            Address::Inline { .. } => self.inline_changed_at,
        };
        changed_at.is_some_and(|changed| {
            cx.background_executor()
                .now()
                .saturating_duration_since(changed)
                < CHANGE_DELAY
        })
    }

    /// Runs `slot` of `target`, unless a confirmation waits. A destructive
    /// action of a row asks first while the user has that on.
    ///
    /// The task answers with what became of it. Dropping the task drops
    /// what the answer does to the launcher as well, so a caller that does
    /// not wait for it detaches it.
    pub(super) fn run(
        &mut self,
        target: Runnable,
        slot: Slot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<RunOutcome> {
        let nothing_ran = |why| Task::ready(RunOutcome::Answered(ActionAnswer::NothingRan(why)));
        // While a confirmation waits its buttons answer; no key or click
        // below it runs anything.
        if self.confirm.is_some() {
            return Task::ready(RunOutcome::ConfirmationWaits);
        }
        // A row runs only as it reads now. A click runs what the frame
        // under the pointer drew, so a row that went or changed since then
        // runs nothing.
        let row = match &target.address {
            Address::Row { entry: address } => {
                let current = self
                    .results
                    .position(&address.gadget, &address.item)
                    .and_then(|at| self.results.row(at));
                match (current, &target.shown) {
                    (Some(current), Some(shown)) if same_row(shown, &current) => Some(current),
                    _ => return nothing_ran(NothingRan::Gone),
                }
            }
            Address::Inline { .. } => None,
        };
        let Some(action) = target
            .actions
            .iter()
            .find(|action| action.slot == slot)
            .cloned()
        else {
            return nothing_ran(NothingRan::EmptySlot);
        };
        // Read from the settings model, so a switch flipped a moment ago
        // counts before it is saved.
        let asks = action.destructive
            && lifecycle::services(cx)
                .settings
                .read(cx)
                .get::<setting_keys::ConfirmDestructive>();
        if asks && let Some(row) = row {
            // Opening the question is an interaction of its own, so nothing
            // a gadget still wants from before it takes the question away.
            lifecycle::interaction(cx).bump();
            self.ask(
                confirm::Confirmation {
                    slot,
                    label: slots::action_label(&action, &target.title),
                    title: target.title,
                    target: confirm::ConfirmTarget::Row(row),
                },
                cx,
            );
            return Task::ready(RunOutcome::AskedFirst);
        }
        self.execute(target, slot, window, cx)
    }

    /// Runs `slot` of `target` on core's blocking pool, which takes the job
    /// before this returns. A failure shows in the footer.
    ///
    /// The launcher does not own the task: an action that moved focus away
    /// has already hidden the launcher when its result arrives, and the
    /// result still has to apply. Only what acts on a launcher (`Dismiss`)
    /// checks that the window it started in is still the open one. The
    /// footer line goes through the view, which is gone by then.
    pub(super) fn execute(
        &mut self,
        target: Runnable,
        slot: Slot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<RunOutcome> {
        self.footer_line = None;
        let jobs = lifecycle::services(cx).jobs.clone();
        let origin = window.window_handle();
        // The action is an interaction of its own. Its number is taken
        // here, on the key press, and not when the job runs.
        let stamp = lifecycle::interaction(cx).bump();
        let job = match &target.address {
            Address::Row { entry } => jobs.execute(entry, slot, stamp, cx),
            Address::Inline { owner, key, serial } => {
                jobs.execute_inline(owner, key, *serial, slot, stamp, cx)
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = match job.await {
                Ok(answer) => answer,
                Err(error) => {
                    let reason = error.to_string();
                    let line = FooterLine::failure(&target.title, &reason);
                    torchsnap_ui::released::ignore_released(
                        this.update(cx, |this, cx| this.show_footer(line, cx)),
                    );
                    return RunOutcome::Failed(reason);
                }
            };
            match &answer {
                ActionAnswer::Dismiss => {
                    // Deferred, since `update` runs inside an update of the
                    // very window that a dismiss has to update.
                    torchsnap_ui::released::ignore_released(cx.update(|_, cx| {
                        cx.defer(move |cx| lifecycle::dismiss_if_current(origin, cx));
                    }));
                }
                ActionAnswer::KeepOpen | ActionAnswer::NothingRan(_) => {}
                ActionAnswer::OpenView(request) => {
                    // A view an action asks for is its own gadget's.
                    let gadget = match &target.address {
                        Address::Row { entry } => entry.gadget.clone(),
                        Address::Inline { owner, .. } => owner.clone(),
                    };
                    let request =
                        gadget_view::stack::RequestedView::of(gadget, request.clone());
                    torchsnap_ui::released::ignore_released(this.update_in(
                        cx,
                        |this, window, cx| {
                            // The view would take the place of what the
                            // user turned to since: a hide, a new show or
                            // more input, each an interaction of its own,
                            // leaves the request unanswered.
                            if lifecycle::interaction(cx).current() != stamp.value {
                                log::debug!(view:% = request.view; "Dropped a late request to open the view {}: the user did something since", request.view);
                                return;
                            }
                            this.open_requested_view(
                                request,
                                gadget_view::stack::OpenOrigin::Results,
                                stamp,
                                window,
                                cx,
                            );
                        },
                    ));
                }
            }
            RunOutcome::Answered(answer)
        })
    }
}
