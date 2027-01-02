// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The confirmation of a destructive action of a view's actionable or of a
//! result row: `<label>: <title>?` in the kit's dialog over the launcher's
//! card, with Cancel and the action.
//!
//! The launcher builds the dialog from host strings, so a gadget never sees
//! or shapes it, and draws it through the renderer as a view's own dialog
//! is drawn, with [`Answer`] as its messages. Focus opens on the action's
//! button: Return or Space presses the selected button, Tab and the arrows
//! move between the two, and Escape cancels. The launcher's key rule
//! (`Launcher::key_rule`) drops a repeat of Return or Space before it
//! reaches the buttons, so the Return that asked does not also answer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, SharedString, Styled, WeakEntity, Window, div,
};
use torchsnap_ui::actions::{FocusNext, FocusPrev};
use torchsnap_ui::layout::Card;
use torchsnap_ui::primitive::keyboard::Keyboard;
use torchsnap_ui::primitive::report::FrameReport;
use torchsnap_ui::primitive::{ActionableState, ModalArea, TreeElement, TreeOwner};
use torchsnap_ui::released::ignore_released;
use torchsnap_ui::text::time_format::{Now, TimeSource};
use torchsnap_ui_kit::components::{Dialog, DialogAction, dialog};
use torchsnap_ui_kit::stops::Stop;
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::tokens::Scale;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot};

use super::gadget_view::node_at;
use super::keys::{CONFIRM_CONTEXT, CONTENT_FOCUS};
use super::run_action::Runnable;
use super::{Launcher, lifecycle};
use crate::ports::activation::UserActivation;
use crate::ports::launcher::SourcedEntry;

/// A destructive action waiting for the user's word: its slot on the
/// `target`, and the words the question uses.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Confirmation {
    pub(super) slot: Slot,
    /// The action's label, as the footer names it.
    pub(super) label: String,
    pub(super) title: String,
    pub(super) target: ConfirmTarget,
}

/// A question that waits for its answer, with the keyboard of its dialog.
pub(super) struct WaitingConfirmation {
    pub(super) question: Confirmation,
    pub(super) keys: ConfirmKeys,
}

/// What a confirmation runs its slot on.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ConfirmTarget {
    /// An actionable of the shown view, at its UI tree path, with what it
    /// showed when the question opened. A newer tree in which the
    /// actionable at that path shows or runs otherwise ends the question,
    /// so confirming runs the same action, found again in the tree painted
    /// by then.
    ViewActionable {
        version: u64,
        path: String,
        /// The actionable as it was drawn, its actions included.
        shown: torchsnap_ui_kit::Primitive<String>,
    },
    /// A result row as it read when the question opened. A search message
    /// after which no row reads and runs the same ends the question.
    Row(SourcedEntry),
}

/// What a button of the confirmation answers: the message type of its
/// kit dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Confirm,
    Cancel,
}

impl Confirmation {
    /// `<label>: <title>?`, or `<title>?` when the title starts with the
    /// label as a whole word, as "Empty Trash" does with "Empty".
    pub(super) fn question(&self) -> String {
        let title = self.title.to_lowercase();
        let label = self.label.to_lowercase();
        let named = title
            .strip_prefix(&label)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
        if named {
            format!("{}?", self.title)
        } else {
            format!("{}: {}?", self.label, self.title)
        }
    }

    /// The kit dialog that asks the question: in danger, with the warning
    /// icon, the action's label on the confirm button and Cancel beside it.
    pub(super) fn dialog(&self) -> Primitive<Answer> {
        dialog(Dialog {
            key: "confirmation".into(),
            tone: Scale::Danger,
            icon: Some(Icon::Hero("exclamation-triangle".into())),
            title: Line::sanitized(&self.question()),
            message: None,
            confirm: DialogAction {
                label: Line::sanitized(&self.label),
                message: Answer::Confirm,
            },
            cancel: Some(DialogAction {
                label: Line::sanitized("Cancel"),
                message: Answer::Cancel,
            }),
        })
    }
}

// =========================================================
// The keyboard of the dialog
// =========================================================

/// The first segment of the confirmation's paths, apart from the view's.
const ROOT: &str = "confirm";

/// The keyboard of a waiting confirmation: its dialog, the renderer's
/// keyboard over it, which keeps the selected button, and the report of
/// the frame that drew it, which holds the buttons' focus handle.
pub(super) struct ConfirmKeys {
    dialog: Arc<Primitive<Answer>>,
    keyboard: Keyboard,
    report: FrameReport,
    /// Whether the focus went onto the buttons since the question opened.
    focused_once: bool,
}

impl ConfirmKeys {
    /// The keyboard of the dialog that asks `confirmation`. It starts on
    /// the dialog's initial button, the action's.
    pub(super) fn new(confirmation: &Confirmation) -> Self {
        let dialog = confirmation.dialog();
        let mut keyboard = Keyboard::new(ROOT);
        keyboard.settle(&dialog, &|_, _| None, true);
        Self {
            dialog: Arc::new(dialog),
            keyboard,
            report: FrameReport::default(),
            focused_once: false,
        }
    }

    /// The selected button's path, which draws it selected.
    fn selected_path(&self) -> Option<SharedString> {
        let current = self.keyboard.current(self.keyboard.active()?)?;
        Some(current.path)
    }

    /// What the selected button answers.
    pub(super) fn selected(&self) -> Option<Answer> {
        let current = self.keyboard.current(self.keyboard.active()?)?;
        answer_of(&self.dialog, &current.key?)
    }

    /// Selects the other button, forward for Tab, Right and Down. The two
    /// take turns, so every step from either end goes round to the other.
    pub(super) fn step(&mut self, forward: bool) {
        let Some(stop) = self.keyboard.active() else {
            return;
        };
        let Some(Stop::Group(group)) = self.keyboard.stops().get(stop) else {
            return;
        };
        let members = &group.members;
        let Some(at) = self.keyboard.current(stop).and_then(|current| {
            members
                .iter()
                .position(|member| member.path == *current.path)
        }) else {
            return;
        };
        let count = members.len();
        let to = members[if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        }]
        .path
        .clone();
        self.keyboard.select_path(&to);
    }

    /// The focus handle of the buttons, once a frame drew them.
    pub(super) fn focus_handle(&self) -> Option<FocusHandle> {
        match self.keyboard.stops().get(self.keyboard.active()?)? {
            Stop::Group(group) => self.report.focus(&group.path),
            _ => None,
        }
    }

    /// Whether the buttons have the focus.
    pub(super) fn focused(&self, window: &Window) -> bool {
        self.focus_handle()
            .is_some_and(|handle| handle.is_focused(window))
    }

    /// The buttons' focus handle the first time a frame drew them, and
    /// `None` after that.
    fn first_focus(&mut self) -> Option<FocusHandle> {
        if self.focused_once {
            return None;
        }
        let handle = self.focus_handle()?;
        self.focused_once = true;
        Some(handle)
    }
}

/// The answer of the button keyed `key` in `node`: its primary command.
/// The dialog's buttons are siblings, so their keys tell them apart.
fn answer_of(node: &Primitive<Answer>, key: &str) -> Option<Answer> {
    match node {
        Primitive::Actionable(actionable) if actionable.key == key => actionable
            .actions
            .primary
            .as_ref()
            .map(|action| action.command),
        Primitive::Div(div) => div.children.iter().find_map(|child| answer_of(child, key)),
        Primitive::Overlay(overlay) => answer_of(&overlay.child, key),
        Primitive::Tabgroup(group) => answer_of(&group.child, key),
        _ => None,
    }
}

// =========================================================
// Drawing
// =========================================================

/// The owner of one frame of the confirmation's tree: its buttons answer
/// through the launcher, the selected one draws selected, and the scrim
/// covers the card.
struct ConfirmOwner {
    launcher: WeakEntity<Launcher>,
    selected: Option<SharedString>,
    /// Whether the buttons have the focus, which draws the selected one
    /// focused.
    focused: bool,
    card: Option<ModalArea>,
    time_source: Arc<dyn TimeSource>,
}

impl ConfirmOwner {
    fn answer(&self, answer: Answer, window: &mut Window, cx: &mut App) {
        ignore_released(
            self.launcher
                .update(cx, |this, cx| this.answer(answer, window, cx)),
        );
    }
}

impl TreeOwner<Answer> for ConfirmOwner {
    fn run(&self, _: &str, slot: Slot, action: &Action<Answer>, window: &mut Window, cx: &mut App) {
        if slot == Slot::Primary {
            self.answer(action.command, window, cx);
        }
    }

    fn dismiss(&self, _: &str, command: &Answer, window: &mut Window, cx: &mut App) {
        self.answer(*command, window, cx);
    }

    fn actionable_state(&self, path: &str) -> ActionableState {
        let selected = self.selected.as_deref() == Some(path);
        ActionableState {
            selected,
            focused: selected && self.focused,
        }
    }

    // `pointed` keeps its default: the pointer leaves the selection where
    // the keyboard put it, so the focused button stays the one Return
    // presses.

    fn now(&self) -> Now {
        self.time_source.now()
    }

    fn modal_area(&self) -> Option<ModalArea> {
        self.card
    }

    // The wrapper around the dialog handles Tab (see `confirmation_dialog`).
    fn moves_tab_itself(&self) -> bool {
        true
    }
}

impl Launcher {
    /// The dialog of the `waiting` confirmation, to be drawn as the last
    /// child of the element that holds the card.
    pub(super) fn confirmation_dialog(
        &self,
        waiting: &WaitingConfirmation,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keys = &waiting.keys;
        let owner = ConfirmOwner {
            launcher: cx.weak_entity(),
            selected: keys.selected_path(),
            focused: keys.focused(window),
            card: self.card_bounds.get().map(|bounds| ModalArea {
                bounds,
                corner_radius: Card::corner_radius(cx),
            }),
            time_source: self.time_source.clone(),
        };
        let framed = cx.weak_entity();
        let tree = TreeElement::new(
            ROOT,
            Arc::clone(&keys.dialog),
            Rc::new(owner) as Rc<dyn TreeOwner<Answer>>,
        )
        .report_to(keys.report.clone())
        .on_frame(move |window, cx| {
            ignore_released(framed.update(cx, |this, cx| this.confirmation_frame(window, cx)));
        });

        let step = |forward: bool| {
            let launcher = cx.weak_entity();
            move |cx: &mut App| {
                ignore_released(launcher.update(cx, |this, cx| {
                    if let Some(waiting) = &mut this.confirm {
                        waiting.keys.step(forward);
                    }
                    cx.notify();
                }));
            }
        };
        let (next, previous) = (step(true), step(false));
        let pressed = cx.weak_entity();
        // The content-focus context turns off the launcher's Return, arrows
        // and slot keys while the buttons have focus; the confirmation's own
        // context gives the arrows to the buttons as Tab. Its handlers sit
        // nearer the focus than the card's focus trap, so Tab walks the two
        // buttons only.
        div()
            .absolute()
            .inset_0()
            .key_context(CONTENT_FOCUS)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .key_context(CONFIRM_CONTEXT)
                    .on_action(move |_: &FocusNext, _, cx| next(cx))
                    .on_action(move |_: &FocusPrev, _, cx| previous(cx))
                    .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                        if !matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            return;
                        }
                        cx.stop_propagation();
                        ignore_released(pressed.update(cx, |this, cx| {
                            let selected = this
                                .confirm
                                .as_ref()
                                .and_then(|waiting| waiting.keys.selected());
                            if let Some(answer) = selected {
                                this.answer(answer, window, cx);
                            }
                        }));
                    })
                    .child(tree),
            )
            .into_any_element()
    }

    /// Asks `confirmation` before its destructive action runs. Its dialog
    /// opens with the action's button selected.
    pub(super) fn ask(&mut self, confirmation: Confirmation, cx: &mut Context<Self>) {
        let keys = ConfirmKeys::new(&confirmation);
        self.confirm = Some(WaitingConfirmation {
            question: confirmation,
            keys,
        });
        cx.notify();
    }

    /// The confirmation's action button: pressing it is the user's input
    /// that confirms.
    pub(super) fn click_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The actionable must show and run as when the question opened, in
        // the tree painted now; otherwise the question ends unanswered.
        if !self.confirmation_holds_on_painted() {
            self.confirm = None;
            cx.notify();
            return;
        }
        let Some(WaitingConfirmation {
            question: confirmation,
            ..
        }) = self.confirm.take()
        else {
            return;
        };
        match confirmation.target {
            ConfirmTarget::ViewActionable { version, path, .. } => {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the key press is the user's input that confirms the view's action"
                )]
                let activation = UserActivation::from_user_input(lifecycle::interaction(cx).bump());
                self.confirm_view_action(confirmation.slot, (version, path), activation, cx);
            }
            ConfirmTarget::Row(entry) => {
                self.execute(Runnable::row(&entry), confirmation.slot, window, cx)
                    .detach();
            }
        }
        cx.notify();
    }

    /// Closes the confirmation without running its action.
    pub(super) fn cancel_confirmation(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            cx.notify();
        }
    }

    /// Runs the destructive action that waited on an actionable of the
    /// view, as the user's fresh `activation` confirmed it. It runs on the
    /// tree painted now: a tree that changed the actionable ended the
    /// question, so it still shows and runs as when the question opened,
    /// while the host may have dropped the table of that older version once
    /// a newer one was painted.
    fn confirm_view_action(
        &mut self,
        slot: Slot,
        (version, path): (u64, String),
        activation: UserActivation,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let Some(open) = &mut self.view else {
            return;
        };
        open.user_input(now);
        let id = open.session.id();
        self.send_held_selection(id, cx);
        let Some(open) = self.view.as_ref() else {
            return;
        };
        let version = open
            .painted
            .as_ref()
            .filter(|(_, tree)| tree.actions.action(&path, slot).is_some())
            .map_or(version, |(painted, _)| *painted);
        let ran = open.session.activate(version, &path, slot, activation);
        if !ran {
            log::debug!(
                path:% = path, thread = torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Session, id.0).to_string().as_str(); "Dropped the confirmed activation of {path} in open view {}",
                id.0
            );
        }
    }

    /// Whether a waiting question about a view's actionable is still about
    /// the actionable as the painted tree has it. A question about a row,
    /// or none, holds.
    pub(super) fn confirmation_holds_on_painted(&self) -> bool {
        let Some(ConfirmTarget::ViewActionable { path, shown, .. }) = self
            .confirm
            .as_ref()
            .map(|waiting| &waiting.question.target)
        else {
            return true;
        };
        self.view
            .as_ref()
            .and_then(|open| open.painted.as_ref())
            .is_some_and(|(_, tree)| node_at(&tree.tree, path) == Some(shown))
    }

    /// The confirmation's answer: the action runs, or the question ends.
    fn answer(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        match answer {
            Answer::Confirm => self.click_confirm(window, cx),
            Answer::Cancel => self.cancel_confirmation(cx),
        }
    }

    /// A frame of the confirmation is laid out. The first that drew the
    /// buttons moves the focus onto them. The overlay focuses its own frame
    /// as it opens, in a call deferred while it was drawn; this one is
    /// deferred later in the same frame, so it runs after it.
    fn confirmation_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self
            .confirm
            .as_mut()
            .and_then(|waiting| waiting.keys.first_focus());
        if let Some(handle) = handle {
            window.defer(cx, move |window, cx| handle.focus(window, cx));
        }
    }
}

#[cfg(test)]
#[path = "confirm_tests.rs"]
mod tests;
