// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's actions, their key bindings and their handlers
//! (`useKeyboardNavigation.ts`, `actionSlots.ts`).
//!
//! The slot keys come from the same table as the footer's key caps
//! (`slots::slot_key`), so a key shown in the footer is the key bound.

use gpui::{Context, InteractiveElement, KeyBinding, Window, actions};
use torchsnap_ui::text::text_field;

use super::Launcher;
use super::session;
use crate::ports::launcher::ActionSlot;
use crate::shared::launcher_parts::slots::{self, ALL_SLOTS};

actions!(launcher, [Cancel, TrapTab]);

/// How far a selection move goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
    PageDown,
    PageUp,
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
        }
    }
}

/// Moves the selection by one step.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct MoveSelection(pub Step);

/// Runs one slot of the selected entry.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct RunSlot(pub ActionSlot);

pub(super) const LAUNCHER_CONTEXT: &str = "Launcher";

/// The key context a slot's binding requires. Enter always belongs to the
/// launcher, so it never reaches the search input; every other slot key
/// requires the selected entry to fill the slot, so an empty slot leaves
/// its key to the input.
fn slot_binding_context(slot: ActionSlot) -> String {
    match slot {
        ActionSlot::Primary => LAUNCHER_CONTEXT.to_owned(),
        _ => format!("{LAUNCHER_CONTEXT} && {}", slots::slot_context_key(slot)),
    }
}

/// The query field's keys with one change. Cmd+Backspace belongs to the
/// field only while the selected entry has no delete slot: the field's
/// context is deeper than the launcher's, so its plain binding would win
/// over the slot's. `!slot_delete` holds while no context on the focus path
/// carries the key.
fn query_field_bindings() -> Vec<KeyBinding> {
    let without_delete_slot = format!(
        "{} && !{}",
        text_field::CONTEXT,
        slots::slot_context_key(ActionSlot::Delete)
    );
    text_field::bindings()
        .into_iter()
        .filter(|binding| binding.keystrokes()[0].inner().unparse() != "cmd-backspace")
        .chain([KeyBinding::new(
            "cmd-backspace",
            text_field::DeleteToStart,
            Some(&without_delete_slot),
        )])
        .collect()
}

/// Every key of the launcher window and its search input.
pub fn bindings() -> Vec<KeyBinding> {
    let ctx = Some(LAUNCHER_CONTEXT);
    let mut bindings = query_field_bindings();
    bindings.extend(
        Step::BINDINGS
            .map(|(keystroke, step)| KeyBinding::new(keystroke, MoveSelection(step), ctx)),
    );
    bindings.extend([
        KeyBinding::new("escape", Cancel, ctx),
        // Focus trap: Tab does nothing, so focus never leaves the input.
        KeyBinding::new("tab", TrapTab, ctx),
        KeyBinding::new("shift-tab", TrapTab, ctx),
    ]);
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
            .on_action(cx.listener(Self::trap_tab))
            .on_action(cx.listener(Self::run_slot_action))
    }

    fn move_selection_action(
        &mut self,
        action: &MoveSelection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.list
            .move_by(action.0.delta(self.list.page_size()), self.results.len());
        cx.notify();
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            cx.defer(session::dismiss);
        } else {
            self.input
                .update(cx, |input, cx| input.set_text("", window, cx));
        }
    }

    fn trap_tab(&mut self, _: &TrapTab, _: &mut Window, _: &mut Context<Self>) {}

    fn run_slot_action(&mut self, action: &RunSlot, _: &mut Window, cx: &mut Context<Self>) {
        self.run_slot(action.0, cx);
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
                "Launcher",
                "Launcher && slot_secondary",
                "Launcher && slot_copy",
                "Launcher && slot_reveal",
                "Launcher && slot_delete",
                "Launcher && slot_open_settings",
            ]
        );
    }
}
