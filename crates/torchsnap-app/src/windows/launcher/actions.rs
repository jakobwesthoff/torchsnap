// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's actions, their key bindings and their handlers
//! (`useKeyboardNavigation.ts` and `actionSlots.ts` under `src/launcher/`
//! at `548d921b`).
//!
//! The slot keys come from the same table as the footer's key caps
//! (`slots::slot_key`), so a key shown in the footer is the key bound.

use gpui::{Context, Focusable as _, InteractiveElement, KeyBinding, Window, actions};
use torchsnap_ui::actions::{FocusNext, FocusPrev};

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
    /// One cell left or right in a view's grid.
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

    /// Rows to move: one for the arrows, `page` for the page keys.
    fn delta(self, page: usize) -> isize {
        match self {
            Step::Next => 1,
            Step::Previous => -1,
            Step::PageDown => page as isize,
            Step::PageUp => -(page as isize),
            Step::Left => -1,
            Step::Right => 1,
        }
    }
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

/// The launcher's context key while the shown view's grid has more than one
/// column. Left and Right then move through its cells; the search field
/// leaves them alone, its bindings require the key's absence.
pub(crate) const GRID_COLUMNS: &str = torchsnap_ui::text::text_field::GRID_COLUMNS;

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
    let grid = format!("{LAUNCHER_CONTEXT} && {GRID_COLUMNS} && !{CONTENT_FOCUS}");
    let detail = format!("{LAUNCHER_CONTEXT} && {DETAIL_OVERFLOW}");
    bindings.extend([
        KeyBinding::new("left", MoveSelection(Step::Left), Some(&grid)),
        KeyBinding::new("right", MoveSelection(Step::Right), Some(&grid)),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("ctrl-d", ScrollDetail(true), Some(&detail)),
        KeyBinding::new("ctrl-u", ScrollDetail(false), Some(&detail)),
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
            // Before the card's trap sees Tab: a waiting confirmation keeps
            // it to the field and its own buttons.
            .capture_action(cx.listener(|this, _: &FocusNext, window, cx| {
                this.step_in_confirmation(true, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &FocusPrev, window, cx| {
                this.step_in_confirmation(false, window, cx);
            }))
            .on_action(cx.listener(Self::move_selection_action))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::scroll_detail_action))
            .on_action(cx.listener(Self::run_slot_action))
    }

    /// Tab and Shift+Tab while a confirmation waits: the field, Cancel and
    /// the action's button, in a circle, so no stop of the view below takes
    /// focus. Without a confirmation the card's trap walks as usual.
    fn step_in_confirmation(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .view
            .as_ref()
            .is_some_and(|open| open.confirm.is_some())
        {
            return;
        }
        let stops = [
            self.input.focus_handle(cx),
            self.confirm_focus.0.clone(),
            self.confirm_focus.1.clone(),
        ];
        let at = stops
            .iter()
            .position(|stop| stop.is_focused(window))
            .unwrap_or(0);
        let next = if forward {
            (at + 1) % stops.len()
        } else {
            (at + stops.len() - 1) % stops.len()
        };
        window.focus(&stops[next], cx);
        cx.stop_propagation();
        cx.notify();
    }

    fn move_selection_action(
        &mut self,
        action: &MoveSelection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stamp = session::interaction(cx).bump();
        // A key that moves the selection overrides a row a Back remembered.
        self.remembered_row = None;
        if self.view.is_some() {
            self.move_view_selection(action.0, stamp, cx);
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
        let page = self.list.page_size();
        let up = matches!(step, Step::Previous | Step::PageUp);
        match self.stop {
            // Down from the view starts the rows at the top: the first row,
            // or for a page key the last row of the first page.
            Stop::Inline if !up && count > 0 => {
                self.stop = Stop::Row;
                self.list.select_first();
                if step == Step::PageDown {
                    self.list.move_by(page as isize - 1, count);
                }
            }
            Stop::Inline => {}
            Stop::Row if up && self.list.selected() == 0 && self.live_inline().is_some() => {
                self.stop = Stop::Inline;
            }
            Stop::Row => self.list.move_by(step.delta(page), count),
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

    fn run_slot_action(&mut self, action: &RunSlot, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.is_some() {
            // The key press is the user's input that runs the view's action.
            let stamp = session::interaction(cx).bump();
            self.run_view_slot(action.0, UserActivation::from_user_input(stamp), cx);
            return;
        }
        self.run_slot(action.0, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::results::PAGE_SIZE;
    use super::*;

    #[test]
    fn arrows_move_one_row_and_page_keys_a_page() {
        let deltas: Vec<(&str, isize)> = Step::BINDINGS
            .iter()
            .map(|(keystroke, step)| (*keystroke, step.delta(PAGE_SIZE)))
            .collect();
        assert_eq!(
            deltas,
            [("down", 1), ("up", -1), ("pagedown", 8), ("pageup", -8)]
        );
    }

    #[test]
    fn page_keys_move_by_the_page_they_are_given() {
        assert_eq!(Step::PageDown.delta(3), 3);
        assert_eq!(Step::PageUp.delta(3), -3);
        assert_eq!(Step::Next.delta(3), 1);
    }

    #[test]
    fn only_enter_is_bound_without_a_filled_slot() {
        let contexts: Vec<String> = ALL_SLOTS.map(slot_binding_context).into();
        assert_eq!(
            contexts,
            [
                "Launcher && !content_focus",
                "Launcher && slot_secondary",
                "Launcher && slot_copy",
                "Launcher && slot_reveal",
                "Launcher && slot_delete",
                "Launcher && slot_open_settings",
            ]
        );
    }
}
