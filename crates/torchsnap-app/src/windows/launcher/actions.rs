// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's actions, their key bindings and their handlers
//! (`useKeyboardNavigation.ts` and `actionSlots.ts` under `src/launcher/`
//! at `548d921b`).
//!
//! The slot keys come from the same table as the footer's key caps
//! (`slots::slot_key`), so a key shown in the footer is the key bound.

use gpui::{Context, InteractiveElement, KeyBinding, Window, actions};
use torchsnap_ui::actions::{FocusNext, FocusPrev};

use super::results::{self, PageTarget};
use super::session;
use super::{Launcher, Stop};
use crate::ports::launcher::ActionSlot;
use crate::shared::launcher_parts::slots::{self, ALL_SLOTS};
use crate::views::activation::UserActivation;

actions!(launcher, [Cancel]);

/// How far a selection move goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
    PageDown,
    PageUp,
    /// One member left or right in a view's tabgroup or grid.
    Left,
    Right,
}

impl Step {
    /// The keys that move the selection, in the launcher's context.
    const BINDINGS: [(&str, Step); 4] = [
        ("down", Step::Next),
        ("up", Step::Previous),
        ("pagedown", Step::PageDown),
        ("pageup", Step::PageUp),
    ];
}

/// Scrolls the shown detail half its height from the field: down for
/// `true` (Ctrl+D), up for `false` (Ctrl+U).
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct ScrollDetail(pub bool);

/// The launcher's context key while the shown detail is taller than its
/// pane; Ctrl+D and Ctrl+U scroll it then, and the field's Ctrl+U does not
/// delete.
pub(crate) const DETAIL_OVERFLOW: &str = "detail_overflow";

/// Scrolls the scrolling `div` of a view that has the focus by a line or,
/// for `page`, by its height; down for `down`.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct ScrollStop {
    pub down: bool,
    pub page: bool,
}

/// The launcher's context key while a scrolling `div` of the view has the
/// focus; the arrows and the page keys scroll it then.
pub(crate) const SCROLLER_FOCUS: &str = "scroller_focus";

/// Moves the selection by one step.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct MoveSelection(pub Step);

/// Runs one slot of the selected entry.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct RunSlot(pub ActionSlot);

pub(super) const LAUNCHER_CONTEXT: &str = "Launcher";

/// The launcher's context key while focus is on a control of the card
/// other than the field. The arrows and Return then reach that control.
pub(crate) const CONTENT_FOCUS: &str = "content_focus";

/// The key context of a waiting confirmation, around its dialog.
pub(super) const CONFIRM_CONTEXT: &str = "LauncherConfirm";

/// The launcher's context key while the shown view's stop that takes the
/// field's keys moves left and right: a grid of more than one column or a
/// row of buttons. Left and Right then move its selection; the search
/// field leaves them alone, its bindings require the key's absence.
pub(crate) const LEFT_RIGHT_TAKEN: &str = torchsnap_ui::text::text_field::LEFT_RIGHT_TAKEN;

/// The key context a slot's binding requires. Enter always belongs to the
/// launcher, so it never reaches the search input; every other slot key
/// requires the selected entry to fill the slot, so an empty slot leaves
/// its key to the input.
fn slot_binding_context(slot: ActionSlot) -> String {
    match slot {
        ActionSlot::Primary => format!("{LAUNCHER_CONTEXT} && !{CONTENT_FOCUS}"),
        _ => format!("{LAUNCHER_CONTEXT} && {}", slots::slot_context_key(slot)),
    }
}

/// Every key of the launcher window. The search input's keys are the
/// text field's, from the keymap's component entry.
pub fn bindings() -> Vec<KeyBinding> {
    let ctx = Some(LAUNCHER_CONTEXT);
    let selection = format!("{LAUNCHER_CONTEXT} && !{CONTENT_FOCUS}");
    let mut bindings: Vec<KeyBinding> = Step::BINDINGS
        .map(|(keystroke, step)| KeyBinding::new(keystroke, MoveSelection(step), Some(&selection)))
        .into();
    let grid = format!("{LAUNCHER_CONTEXT} && {LEFT_RIGHT_TAKEN} && !{CONTENT_FOCUS}");
    // The pane's context sits below the launcher's, and a plain key in a
    // predicate is looked up in the innermost context only.
    let scroller = format!("{LAUNCHER_CONTEXT} > {SCROLLER_FOCUS}");
    bindings.extend(
        [
            ("down", true, false),
            ("up", false, false),
            ("pagedown", true, true),
            ("pageup", false, true),
        ]
        .map(|(keystroke, down, page)| {
            KeyBinding::new(keystroke, ScrollStop { down, page }, Some(&scroller))
        }),
    );
    let detail = format!("{LAUNCHER_CONTEXT} && {DETAIL_OVERFLOW}");
    bindings.extend([
        KeyBinding::new("left", MoveSelection(Step::Left), Some(&grid)),
        KeyBinding::new("right", MoveSelection(Step::Right), Some(&grid)),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("ctrl-d", ScrollDetail(true), Some(&detail)),
        KeyBinding::new("ctrl-u", ScrollDetail(false), Some(&detail)),
    ]);
    // The arrows step between a confirmation's two buttons, as Tab does.
    let confirm = Some(CONFIRM_CONTEXT);
    bindings.extend([
        KeyBinding::new("left", FocusPrev, confirm),
        KeyBinding::new("up", FocusPrev, confirm),
        KeyBinding::new("right", FocusNext, confirm),
        KeyBinding::new("down", FocusNext, confirm),
    ]);
    // Tab and Shift+Tab walk the card's controls; its focus trap keeps
    // them inside.
    bindings.extend(torchsnap_ui::actions::focus_bindings(LAUNCHER_CONTEXT));
    bindings.extend(ALL_SLOTS.map(|slot| {
        KeyBinding::new(
            &slots::slot_key(slot)
                .keystroke()
                .expect("every slot key has a GPUI name"),
            RunSlot(slot),
            Some(&slot_binding_context(slot)),
        )
    }));
    bindings
}

impl Launcher {
    /// Registers the handler of every launcher action on `element`, the
    /// view's root.
    pub(super) fn on_actions<E: InteractiveElement>(element: E, cx: &mut Context<Self>) -> E {
        element
            .on_action(cx.listener(Self::move_selection_action))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::scroll_detail_action))
            .on_action(cx.listener(Self::scroll_stop_action))
            .on_action(cx.listener(Self::run_slot_action))
    }

    fn move_selection_action(
        &mut self,
        action: &MoveSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stamp = session::interaction(cx).bump();
        // A key that moves the selection overrides a row a Back remembered.
        self.remembered_row = None;
        if self.view.is_some() {
            self.move_view_selection(action.0, stamp, Some(window), cx);
            return;
        }
        self.move_selection(action.0);
        cx.notify();
    }

    /// Moves the selection one step through the inline view, which sits
    /// above the first row, and the rows.
    pub(super) fn move_selection(&mut self, step: Step) {
        // The result list is no grid; Left and Right only reach a view's.
        if matches!(step, Step::Left | Step::Right) {
            return;
        }
        self.user_moved = true;
        let count = self.results.len();
        if matches!(step, Step::PageDown | Step::PageUp) {
            self.page_selection(step == Step::PageDown, count);
            return;
        }
        let up = step == Step::Previous;
        match self.stop {
            Stop::Inline if !up && count > 0 => {
                self.stop = Stop::Row;
                self.list.select_first();
            }
            Stop::Inline => {}
            Stop::Row if up && self.list.selected() == 0 && self.live_inline().is_some() => {
                self.stop = Stop::Inline;
            }
            Stop::Row => self.list.move_by(if up { -1 } else { 1 }, count),
        }
    }

    /// Pages the selection through the rows: a page is the rows that fit
    /// beside the inline view, a page down from the view selects the last
    /// row of the first page, and a page up from the first row reaches the
    /// view.
    fn page_selection(&mut self, down: bool, count: usize) {
        let inline_live = self.live_inline().is_some();
        // The selection can rest on a row of a list that emptied under it;
        // the way out is up to the inline view.
        if count == 0 {
            if !down && self.stop == Stop::Row && inline_live {
                self.stop = Stop::Inline;
            }
            return;
        }
        let from = match self.stop {
            Stop::Inline if !inline_live => return,
            Stop::Inline => None,
            Stop::Row => Some(self.list.selected()),
        };
        match results::page_target(from, count, self.list.page_size(), inline_live, down) {
            PageTarget::Row(row) => {
                // From the view the rows show from their top.
                if self.stop == Stop::Inline {
                    self.list.select_first();
                }
                self.stop = Stop::Row;
                self.list.select(row, count);
            }
            PageTarget::Inline => self.stop = Stop::Inline,
            PageTarget::Stay => {}
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.escape(window, cx);
    }

    fn scroll_detail_action(
        &mut self,
        action: &ScrollDetail,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &self.view {
            open.scroll_detail(action.0);
            cx.notify();
        }
    }

    fn scroll_stop_action(
        &mut self,
        action: &ScrollStop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &self.view
            && open
                .keyboard
                .scroll_focused(action.down, action.page, window)
        {
            cx.notify();
        }
    }

    fn run_slot_action(&mut self, action: &RunSlot, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.is_some() {
            // The key press is the user's input that runs the view's action.
            let stamp = session::interaction(cx).bump();
            #[expect(
                clippy::disallowed_methods,
                reason = "the key press is the user's input that runs the view's action"
            )]
            let activation = UserActivation::from_user_input(stamp);
            self.run_view_slot(action.0, activation, Some(window), cx);
            return;
        }
        self.run_slot(action.0, window, cx);
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
