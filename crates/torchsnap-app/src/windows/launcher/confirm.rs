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
//! move between the two, and Escape cancels. A held key that repeats onto
//! the button presses nothing, so the Return that asked does not also
//! answer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Point, SharedString, Styled, WeakEntity, Window, div, px,
};
use torchsnap_markdown::Document;
use torchsnap_ui::actions::{FocusNext, FocusPrev};
use torchsnap_ui::controls::time_label::{Now, TimeSource};
use torchsnap_ui::layout::Card;
use torchsnap_ui::primitive::keyboard::Keyboard;
use torchsnap_ui::primitive::report::FrameReport;
use torchsnap_ui::primitive::stops::TabStop;
use torchsnap_ui::primitive::{ActionableState, ModalArea, Picture, TreeElement, TreeOwner};
use torchsnap_ui::released::ignore_released;
use torchsnap_ui_kit::components::{Dialog, DialogAction, dialog};
use torchsnap_ui_kit::primitives::{DivProps, ImageSource};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::tokens::Scale;
use torchsnap_ui_kit::{Action, Icon, Primitive, Slot};

use super::Launcher;
use super::actions::{CONFIRM_CONTEXT, CONTENT_FOCUS};
use crate::ports::launcher::{ActionSlot, SourcedEntry};

/// A destructive action waiting for the user's word: its slot on the
/// `target`, and the words the question uses.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Confirmation {
    pub(super) slot: ActionSlot,
    /// The action's label, as the footer names it.
    pub(super) label: String,
    pub(super) title: String,
    pub(super) target: ConfirmTarget,
}

/// What a confirmation runs its slot on.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ConfirmTarget {
    /// An actionable of the shown view, at its host path, with what it
    /// showed when the question opened. A newer tree in which the
    /// actionable at that path shows or runs otherwise ends the question,
    /// so confirming runs the same action, found again in the tree painted
    /// by then.
    ViewActionable {
        version: u64,
        path: String,
        key: String,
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
            icon: Some(Icon::HeroIcon("exclamation-triangle".into())),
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
    dialog: Rc<Primitive<Answer>>,
    keyboard: Keyboard,
    report: FrameReport,
    /// Whether the focus went onto the buttons since the question opened.
    focused_once: bool,
}

impl Default for ConfirmKeys {
    fn default() -> Self {
        Self {
            dialog: Rc::new(Primitive::from(DivProps::default())),
            keyboard: Keyboard::new(ROOT),
            report: FrameReport::default(),
            focused_once: false,
        }
    }
}

impl ConfirmKeys {
    /// Takes up the dialog of `confirmation`, a new question. A new
    /// keyboard starts the buttons on the dialog's initial one, the
    /// action's.
    pub(super) fn open(&mut self, confirmation: &Confirmation) {
        let dialog = confirmation.dialog();
        let mut keyboard = Keyboard::new(ROOT);
        keyboard.settle(&dialog, &|_, _| None, true);
        *self = Self {
            dialog: Rc::new(dialog),
            keyboard,
            ..Self::default()
        };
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
        let Some(TabStop::Group { members, .. }) = self.keyboard.stops().get(stop) else {
            return;
        };
        let Some(at) = self
            .keyboard
            .current(stop)
            .and_then(|current| members.iter().position(|member| *member == current.path))
        else {
            return;
        };
        let count = members.len();
        let to = members[if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        }]
        .clone();
        self.keyboard.select_path(&to);
    }

    /// The focus handle of the buttons, once a frame drew them.
    pub(super) fn focus_handle(&self) -> Option<FocusHandle> {
        match self.keyboard.stops().get(self.keyboard.active()?)? {
            TabStop::Group { path, .. } => self.report.focus(path),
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
            disabled: false,
        }
    }

    // The dialog holds no list, image, picture icon or markdown.

    fn selected_index(&self, _: &str) -> Option<u32> {
        None
    }

    fn image(&self, _: &str, _: &ImageSource) -> Picture {
        Picture::Failed
    }

    fn icon_image(&self, _: &Icon, _: f32) -> Picture {
        Picture::Failed
    }

    fn document(&self, _: &str, _: &Block) -> Option<Arc<Document>> {
        None
    }

    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    // The pointer leaves the selection where the keyboard put it, so the
    // focused button stays the one Return presses.
    fn pointed(&self, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        self.time_source.now()
    }

    fn modal_area(&self) -> Option<ModalArea> {
        self.card
    }
}

impl Launcher {
    /// The waiting confirmation's dialog, to be drawn as the last child of
    /// the element that holds the card.
    pub(super) fn confirmation_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keys = &self.confirm_keys;
        let owner = ConfirmOwner {
            launcher: cx.weak_entity(),
            selected: keys.selected_path(),
            focused: keys.focused(window),
            card: self.card_bounds.get().map(|bounds| ModalArea {
                bounds,
                corner_radius: px(Card::CORNER_RADIUS),
            }),
            time_source: self.time_source.clone(),
        };
        let framed = cx.weak_entity();
        let tree = TreeElement::new(
            ROOT,
            Rc::clone(&keys.dialog),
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
                    this.confirm_keys.step(forward);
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
                        // The platform repeats a key that stays down; a
                        // repeat presses nothing.
                        if event.is_held {
                            return;
                        }
                        ignore_released(pressed.update(cx, |this, cx| {
                            if let Some(answer) = this.confirm_keys.selected() {
                                this.answer(answer, window, cx);
                            }
                        }));
                    })
                    .child(tree),
            )
            .into_any_element()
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
        if let Some(handle) = self.confirm_keys.first_focus() {
            window.defer(cx, move |window, cx| handle.focus(window, cx));
        }
    }
}

#[cfg(test)]
#[path = "confirm_tests.rs"]
mod tests;
