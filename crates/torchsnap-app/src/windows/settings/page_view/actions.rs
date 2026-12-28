// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `action` item: its button, what it shows while the action runs
//! and the message or error it reports.

use super::{ActionOutcome, PageView, Pos, selected_as};
use crate::ports::PortError;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, ElementId, Hsla, IntoElement,
    ParentElement as _, Styled as _, Task, WeakEntity, Window, div,
};
use std::time::Duration;
use torchsnap_base::settings::page::{ActionStyle, Item};
use torchsnap_ui::controls::{Button, ConfirmButton};
use torchsnap_ui::layout::row_note::RowNote;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme::Theme;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::Scale;

/// How long a message an action returned stays fully visible.
pub const MESSAGE_SHOWN_DURATION: Duration = Duration::from_secs(6);

/// How long the message takes to fade out after that.
pub const MESSAGE_FADE_DURATION: Duration = Duration::from_millis(300);

/// The caption of an action's button when its item sets none. The row
/// carries the action's own label, so the button names what pressing it
/// does.
const ACTION_CAPTION: &str = "Run";

/// What the button of an action says. The caption is also the name
/// assistive technology reads, since `Button` and `ConfirmButton` name
/// themselves by their label.
pub(super) fn action_caption(button: Option<&str>) -> &str {
    button.unwrap_or(ACTION_CAPTION)
}

#[derive(Default)]
pub(super) struct ActionState {
    pub(super) running: bool,
    pub(super) error: Option<String>,
    pub(super) message: Option<Message>,
    pub(super) task: Option<Task<()>>,
    pub(super) fade: Option<Task<()>>,
}

pub(super) struct Message {
    pub(super) text: String,
    pub(super) fading: bool,
}

impl PageView {
    pub(super) fn run_action(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let Some(Item::Action { action, .. }) = self.item(pos) else {
            return;
        };
        if self.actions.get(&pos).is_some_and(|state| state.running) {
            return;
        }
        let running = self.source.run(&action.clone(), cx);
        let state = self.actions.entry(pos).or_default();
        state.running = true;
        state.error = None;
        state.message = None;
        state.fade = None;
        state.task = Some(cx.spawn(async move |this, cx| {
            let result = running.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.action_finished(pos, result, cx)),
            );
        }));
        cx.notify();
    }

    pub(super) fn action_finished(
        &mut self,
        pos: Pos,
        result: Result<ActionOutcome, PortError>,
        cx: &mut Context<Self>,
    ) {
        let state = self.actions.entry(pos).or_default();
        state.running = false;
        state.task = None;
        match result {
            Ok(ActionOutcome {
                message: Some(text),
            }) => {
                state.message = Some(Message {
                    text,
                    fading: false,
                });
                self.fade_message_later(pos, cx);
            }
            Ok(ActionOutcome { message: None }) => {}
            Err(error) => state.error = Some(error.to_string()),
        }
        // What an action changed shows in the stats whether it worked or
        // failed halfway.
        self.reload_stats(cx);
        cx.notify();
    }

    pub(super) fn fade_message_later(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let fade = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MESSAGE_SHOWN_DURATION).await;
            let fading = this
                .update(cx, |this, cx| {
                    let reduce_motion = Theme::of(cx).reduce_motion;
                    let state = this.actions.entry(pos).or_default();
                    if reduce_motion {
                        state.message = None;
                    } else if let Some(message) = &mut state.message {
                        message.fading = true;
                    }
                    cx.notify();
                    !reduce_motion
                })
                .unwrap_or(false);
            if !fading {
                return;
            }
            cx.background_executor().timer(MESSAGE_FADE_DURATION).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.actions.entry(pos).or_default().message = None;
                cx.notify();
            }));
        });
        self.actions.entry(pos).or_default().fade = Some(fade);
    }

    pub(super) fn action_button(
        &self,
        pos: Pos,
        style: ActionStyle,
        button: Option<&str>,
        confirm: Option<&str>,
        off: bool,
        weak: WeakEntity<Self>,
    ) -> AnyElement {
        let caption = action_caption(button).to_owned();
        let id = self.element_id(pos, "action");
        let run = move |_: &mut Window, cx: &mut App| {
            torchsnap_ui::released::ignore_released(
                weak.update(cx, |this, cx| this.run_action(pos, cx)),
            );
        };
        match confirm {
            // The question the item asks is the label of the button that
            // confirms, since the control has no line of text of its own.
            Some(question) => ConfirmButton::new(id, caption, question.to_owned(), "Cancel")
                .small()
                .disabled(off)
                .on_confirm(run)
                .into_any_element(),
            None => Button::new(id, caption)
                .kind(match style {
                    ActionStyle::Normal => ButtonKind::Outline,
                    ActionStyle::Destructive => ButtonKind::Filled(Scale::Danger),
                })
                .small()
                .disabled(off)
                .on_click(run)
                .into_any_element(),
        }
    }

    pub(super) fn message_note(&self, pos: Pos, message: &Message, color: Hsla) -> AnyElement {
        let note = div().child(RowNote::new(
            ElementId::from(self.element_id(pos, "message")),
            message.text.clone(),
            color,
        ));
        let selector = format!("action-message-{}-{}", pos.0, pos.1);
        let note = if message.fading {
            note.with_animation(
                self.element_id(pos, "fade"),
                Animation::new(MESSAGE_FADE_DURATION),
                |note, progress| note.opacity(1.0 - progress),
            )
            .into_any_element()
        } else {
            note.into_any_element()
        };
        selected_as(selector, note).into_any_element()
    }
}

#[cfg(test)]
impl PageView {
    pub(crate) fn action_error(&self, pos: Pos) -> Option<String> {
        self.actions.get(&pos)?.error.clone()
    }

    pub(crate) fn action_message(&self, pos: Pos) -> Option<String> {
        Some(self.actions.get(&pos)?.message.as_ref()?.text.clone())
    }
}
