// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutRecorder`: shows a shortcut and records a new one.
//!
//! The rules and the state machine live in [`super::shortcut_combo`]. This
//! file feeds them GPUI's events. While recording, three things happen:
//!
//! - `App::intercept_keystrokes` stops the app's key bindings from firing
//!   on the keys being recorded. It sees key-downs and standalone modifier
//!   releases only.
//! - [`KeySource::physical_key`] tells the physical key, which a
//!   `Keystroke` cannot (it carries the layout's character). It is read
//!   inside the interceptor, the one place the platform still holds the
//!   key event.
//! - [`KeySource::pause_hotkeys`] stops the registered global shortcuts, so
//!   the current global shortcut reaches the recorder instead of
//!   triggering its own action.
//!
//! Key-ups and modifier changes reach the recorder through its own
//! element, which takes focus for the recording and ends it when it loses
//! focus.
//!
//! The recording ends at the press of the non-modifier key. That key is
//! still down at that moment, so the interceptor stays until its key-up and
//! swallows the key's auto-repeats, which would otherwise fire the app's
//! binding for the combination just recorded.
//!
//! Combinations the system takes first (Cmd+Space, Cmd+Tab, Ctrl+Space)
//! never arrive. The recorder sees only the modifiers, treats that as no
//! input, and its hint promises none of them.

/// What the recorder needs from the operating system. This crate cannot
/// name the platform crate, so the recorder's caller supplies this.
pub trait KeySource {
    /// The virtual key code of the key event being dispatched. Read inside
    /// the key callback only.
    fn physical_code(&self) -> Option<u16>;
    /// That key, which follows the physical key on every keyboard layout.
    /// `None` for modifiers and for keys no global shortcut can use.
    fn physical_key(&self) -> Option<PhysicalKey>;
    /// Starts a recording: the current shortcuts stop firing, so a
    /// combination that is registered reaches the recorder.
    fn pause_hotkeys(&self);
    /// Ends the recording and registers the shortcuts again.
    fn resume_hotkeys(&self);
}

// =========================================================
// The recorder
// =========================================================

use crate::flex::h_flex;
use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    Context, ElementId, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyUpEvent,
    Keystroke, ModifiersChangedEvent, ParentElement, Render, SharedString, Styled, Subscription,
    Text, Window, div, px,
};

use super::shortcut_combo::{Effect, HintKind, Input, LABELS, Recorder};
use super::{Button, ShortcutKeys};
use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::assets::HeroIconAssets;
use crate::icon::Icon;
use crate::keys::{Modifiers, PhysicalKey, caps_of_accelerator, spoken_of_accelerator};
use crate::theme::{self, IconStep};
use crate::traits::{Disableable, Sizable};

/// What a recorder reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutRecorderEvent {
    /// A complete combination was recorded, as the accelerator string the
    /// settings store. The recorder keeps showing its old value until the
    /// owner calls [`ShortcutRecorder::set_value`].
    Changed(String),
}

/// Every user-facing string of a [`ShortcutRecorder`], so the owner of the
/// widget decides the wording and the language. The key names a spoken
/// combination is built from come from [`crate::keys`].
#[derive(Debug, Clone)]
pub struct RecorderText {
    /// The line below an idle recording, which says how to record.
    pub hint_idle: SharedString,
    /// The line that replaces it after a key was refused.
    pub hint_rejected: SharedString,
    /// The name of the button that cancels a recording.
    pub cancel: SharedString,
    /// The label of the button that starts a recording.
    pub change_button: SharedString,
    /// The preview while no key is held yet.
    pub waiting: SharedString,
    /// The name of the key group of a recorder without a label.
    pub group: SharedString,
    /// The spoken form of a shortcut that is not set.
    pub not_set: SharedString,
    /// The name of the change button for a recorder with a `label` (or
    /// none) and the spoken combination it holds now.
    pub change_name: fn(label: Option<&str>, combo: &str) -> String,
    /// The announcement after a recording committed, given the spoken
    /// combination.
    pub committed: fn(combo: &str) -> String,
}

pub struct ShortcutRecorder {
    text: RecorderText,
    id: SharedString,
    value: String,
    label: Option<SharedString>,
    announcement: Option<SharedString>,
    disabled: bool,
    key_source: Rc<dyn KeySource>,
    recorder: Recorder,
    focus: FocusHandle,
    /// The Change button's handle, for a window that moves focus to it.
    change_focus: FocusHandle,
    interceptor: Option<Subscription>,
    /// The key that committed the last recording and is still down.
    swallowed: Option<String>,
    _blur: Subscription,
}

impl EventEmitter<ShortcutRecorderEvent> for ShortcutRecorder {}

/// The names `Keystroke::key` has for a modifier released on its own.
const MODIFIER_KEYS: [&str; 5] = ["shift", "control", "alt", "platform", "function"];

fn modifiers(held: gpui::Modifiers) -> Modifiers {
    Modifiers {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        command: held.platform,
    }
}

impl ShortcutRecorder {
    /// A recorder showing the accelerator `value`. `id` prefixes the ids
    /// of its parts, so it must be unique in the window.
    pub fn new(
        id: impl Into<SharedString>,
        value: impl Into<String>,
        key_source: Rc<dyn KeySource>,
        text: RecorderText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // Focus moving elsewhere ends the recording, so the paused
        // shortcuts always come back.
        let blur = cx.on_blur(&focus, window, |this, _, cx| this.cancel(cx));
        Self {
            text,
            id: id.into(),
            value: value.into(),
            label: None,
            announcement: None,
            disabled: false,
            key_source,
            recorder: Recorder::new(),
            focus,
            change_focus: cx.focus_handle(),
            interceptor: None,
            swallowed: None,
            _blur: blur,
        }
    }

    /// Puts keyboard focus on the Change button, for a window that moves
    /// focus there from code. Returns whether the button takes it: a
    /// disabled recorder does not.
    pub fn focus_change(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.disabled {
            return false;
        }
        // A recording has no Change button on screen. Ending it first
        // leaves the button for focus to land on.
        self.cancel(cx);
        self.change_focus.focus(window, cx);
        true
    }

    /// A recorder in a state a story shows, without a recording's side
    /// effects: `inputs` go straight to the state machine. A recording
    /// reaches those states only through a click and key events, which a
    /// story's render function cannot send.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn staged(mut self, inputs: impl IntoIterator<Item = Input>) -> Self {
        for input in inputs {
            self.recorder.handle(input);
        }
        self
    }

    /// The accelerator shown while not recording.
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.value = value.into();
        cx.notify();
    }

    /// Names the shortcut for assistive technology, such as "Global
    /// Shortcut". Without it a page of recorders has several buttons
    /// that sound alike.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn change_button_name(&self) -> String {
        (self.text.change_name)(self.label.as_deref(), &self.spoken_value())
    }

    fn spoken_value(&self) -> String {
        let spoken = spoken_of_accelerator(&self.value);
        if spoken.is_empty() {
            self.text.not_set.to_string()
        } else {
            spoken
        }
    }

    /// The key caps as one node whose value is the combination in words,
    /// since the caps themselves are drawn text no reader sees.
    fn combo_accessible(&self) -> Accessible {
        let name = self.label.clone().unwrap_or(self.text.group.clone());
        Accessible::labelled(Role::Group, name).valued(self.spoken_value())
    }

    /// The hint line as a status. Its text is a string child, which no
    /// reader sees, so the label carries it.
    fn hint_accessible(&self) -> Accessible {
        Accessible::labelled(Role::Status, self.hint())
    }

    /// The line shown while a recording waits for the first key, as a text
    /// node keyed by this recorder, so several recorders in one window
    /// never share an id.
    fn waiting_line(&self) -> Text {
        a11y_text::text(
            &ElementId::from(self.id.clone()),
            "waiting",
            self.text.waiting.clone(),
        )
    }

    /// The sentence announced after a recording committed, until the next
    /// one starts.
    fn announcement(&self) -> Option<&SharedString> {
        self.announcement.as_ref()
    }

    /// A disabled recorder cannot start a recording. One in progress ends.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        // An owner may pass the state on every frame, and a notify per
        // frame would redraw the window without end.
        if self.disabled == disabled {
            return;
        }
        self.disabled = disabled;
        if disabled {
            self.cancel(cx);
        }
        cx.notify();
    }

    pub fn is_recording(&self) -> bool {
        self.recorder.is_recording()
    }

    /// The key caps on show: the preview while recording, the value
    /// otherwise.
    pub fn shown_caps(&self) -> Vec<String> {
        if self.is_recording() {
            self.recorder.preview_caps()
        } else {
            caps_of_accelerator(&self.value)
        }
    }

    /// The line shown below the recorder while recording.
    pub fn hint(&self) -> SharedString {
        match self.recorder.hint() {
            HintKind::Idle => self.text.hint_idle.clone(),
            HintKind::Rejected => self.text.hint_rejected.clone(),
        }
    }

    /// Starts a recording. Does nothing while disabled or already
    /// recording.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.is_recording() {
            return;
        }
        self.key_source.pause_hotkeys();
        self.announcement = None;
        self.swallowed = None;
        self.recorder.handle(Input::Start);
        // A modifier already down when the recording starts shows at once.
        self.recorder
            .handle(Input::Modifiers(modifiers(window.modifiers())));
        self.focus.focus(window, cx);

        let this = cx.weak_entity();
        self.interceptor = Some(cx.intercept_keystrokes(move |event, window, cx| {
            // A modifier released on its own reaches the element's own
            // modifiers listener, which a stopped event would skip.
            if MODIFIER_KEYS.contains(&event.keystroke.key.as_str()) {
                return;
            }
            let Some(this) = this.upgrade() else {
                return;
            };
            if !this.read(cx).focus.is_focused(window) {
                return;
            }
            let consumed = this.update(cx, |this, cx| this.on_keystroke(&event.keystroke, cx));
            if consumed {
                cx.stop_propagation();
            }
        }));
        cx.notify();
    }

    /// Ends a recording without a result.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.feed(Input::Cancel, cx);
        self.stop_swallowing();
    }

    /// Lets the keys through again once the committed key is released or
    /// the recorder lost its focus. A recording that began since keeps its
    /// interceptor.
    fn stop_swallowing(&mut self) {
        self.swallowed = None;
        if !self.is_recording() {
            self.interceptor = None;
        }
    }

    /// Handles a key-down while the interceptor is installed. Returns
    /// whether the app's bindings must not see it.
    fn on_keystroke(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if let Some(swallowed) = &self.swallowed {
            if *swallowed == keystroke.key {
                return true;
            }
            // The key-up never came, and the person went on typing.
            self.stop_swallowing();
            return false;
        }
        if keystroke.key == "escape" {
            self.feed(Input::Cancel, cx);
            return true;
        }
        // The keystroke carries the layout's character, so the physical key
        // comes from the platform, read while the event is being
        // dispatched.
        let key = self.key_source.physical_key();
        let effect = self.feed(
            Input::KeyDown {
                modifiers: modifiers(keystroke.modifiers),
                key,
            },
            cx,
        );
        if matches!(effect, Effect::Commit(_)) {
            self.swallowed = Some(keystroke.key.clone());
        }
        true
    }

    fn feed(&mut self, input: Input, cx: &mut Context<Self>) -> Effect {
        if !self.is_recording() {
            return Effect::None;
        }
        let effect = self.recorder.handle(input);
        if effect != Effect::None {
            // The shortcuts come back before the owner hears of the new
            // one, so registering it works against live shortcuts.
            self.key_source.resume_hotkeys();
        }
        if effect == Effect::Cancelled {
            self.interceptor = None;
        }
        if let Effect::Commit(combo) = &effect {
            let spoken = combo.spoken(LABELS);
            self.announcement = Some((self.text.committed)(&spoken).into());
            cx.emit(ShortcutRecorderEvent::Changed(combo.accelerator()));
        }
        cx.notify();
        effect
    }
}

impl Drop for ShortcutRecorder {
    fn drop(&mut self) {
        if self.is_recording() {
            self.key_source.resume_hotkeys();
        }
    }
}

impl Render for ShortcutRecorder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let recording = self.is_recording();
        let this = cx.weak_entity();

        let controls = if recording {
            let caps = self.recorder.preview_caps();
            let preview = if caps.is_empty() {
                div()
                    .debug_selector({
                        let selector = format!("{}-waiting", self.id);
                        move || selector
                    })
                    .text_scale_size(TextSize::Sm, &crate::theme::metrics(cx))
                    .italic()
                    .text_color(palette.text_muted)
                    .child(self.waiting_line())
                    .into_any_element()
            } else {
                ShortcutKeys::new(caps)
                    .spoken(
                        element_id(&self.id, "preview"),
                        self.recorder.preview_spoken(),
                    )
                    .into_any_element()
            };
            let cancel = Button::icon(
                element_id(&self.id, "cancel-button"),
                Icon::hero(&HeroIconAssets::new(), "x-mark").size(IconStep::Sm),
                self.text.cancel.clone(),
            )
            .small()
            .on_click(move |_, cx| {
                crate::released::ignore_released(this.update(cx, |this, cx| this.cancel(cx)));
            });
            h_flex()
                .items_center()
                .gap(px(10.))
                .child(preview)
                .child(selectable(&self.id, "cancel", cancel))
        } else {
            let change = Button::new(
                element_id(&self.id, "change-button"),
                self.text.change_button.clone(),
            )
            .aria_label(self.change_button_name())
            .track_focus(&self.change_focus)
            .small()
            .disabled(self.disabled)
            .on_click(move |window, cx| {
                crate::released::ignore_released(
                    this.update(cx, |this, cx| this.start(window, cx)),
                );
            });
            h_flex()
                .items_center()
                .gap(px(10.))
                .child(
                    self.combo_accessible().apply(
                        div()
                            .id(element_id(&self.id, "combo"))
                            .child(ShortcutKeys::new(caps_of_accelerator(&self.value))),
                    ),
                )
                .child(selectable(&self.id, "change", change))
        };

        let hint = recording.then(|| {
            let colour = if self.recorder.is_rejected() {
                palette.accent_text
            } else {
                palette.text_muted
            };
            self.hint_accessible().apply(
                div()
                    .id(element_id(&self.id, "hint"))
                    .max_w(px(256.))
                    .text_right()
                    .text_scale(TextSize::Xs, &crate::theme::metrics(cx))
                    .text_color(colour)
                    .child(self.hint()),
            )
        });

        // A node with no size is still in the accessibility tree, so the
        // reader says the result without a visible line.
        let announcement = self.announcement().cloned().map(|text| {
            Accessible::labelled(Role::Status, text).apply(
                div()
                    .id(element_id(&self.id, "announcement"))
                    .size(px(0.))
                    .overflow_hidden(),
            )
        });

        div()
            .id(ElementId::from(self.id.clone()))
            .track_focus(&self.focus)
            .on_key_up(cx.listener(|this, _: &KeyUpEvent, _, cx| {
                this.feed(Input::KeyUp, cx);
                this.stop_swallowing();
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.feed(Input::Modifiers(modifiers(event.modifiers)), cx);
            }))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(4.))
            .child(controls)
            .children(hint)
            .children(announcement)
    }
}

fn element_id(id: &SharedString, part: &str) -> ElementId {
    ElementId::from(SharedString::from(format!("{id}-{part}")))
}

/// Wraps `element` so a test can find it under `<id>-<part>`.
fn selectable(id: &SharedString, part: &str, element: impl IntoElement) -> impl IntoElement {
    crate::layout::selectable(format!("{id}-{part}"), element)
}

#[cfg(test)]
#[path = "shortcut_recorder_tests.rs"]
mod tests;
