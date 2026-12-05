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
//! - [`KeySource::physical_name`] names the physical key, which a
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
    /// The accelerator name of that key (`A` for the A key, `Space`), which
    /// follows the physical key on every keyboard layout. `None` for
    /// modifiers and for keys no global shortcut can use.
    fn physical_name(&self) -> Option<&'static str>;
    /// Starts a recording: the current shortcuts stop firing, so a
    /// combination that is registered reaches the recorder.
    fn pause_hotkeys(&self);
    /// Ends the recording and registers the shortcuts again.
    fn resume_hotkeys(&self);
}

// =========================================================
// The recorder
// =========================================================

use std::rc::Rc;

use gpui::{
    Context, ElementId, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyUpEvent,
    Keystroke, ModifiersChangedEvent, ParentElement, Render, SharedString, Styled, Subscription,
    Text, Window, div, px,
};

use super::shortcut_combo::{Effect, HintKind, Input, Recorder};
use super::{Button, ShortcutKeys};
use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::assets::HeroIconAssets;
use crate::icon::Icon;
use crate::keys::{Modifiers, caps_of_accelerator, spoken_combo};
use crate::theme;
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
    /// effects: `inputs` go straight to the state machine.
    pub(crate) fn staged(mut self, inputs: impl IntoIterator<Item = Input>) -> Self {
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
        spoken_combo(&caps_of_accelerator(&self.value), &self.text.not_set)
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

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// A disabled recorder cannot start a recording. One in progress ends.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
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
        // The keystroke carries the layout's character, so the name of the
        // physical key comes from the platform, read while the event is
        // being dispatched.
        let key = self.key_source.physical_name().map(str::to_owned);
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
            let spoken = spoken_combo(&combo.caps(), &self.text.not_set);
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
                    .text_size(px(12.))
                    .italic()
                    .text_color(palette.text_muted)
                    .child(self.waiting_line())
                    .into_any_element()
            } else {
                ShortcutKeys::new(caps)
                    .spoken(element_id(&self.id, "preview"))
                    .into_any_element()
            };
            let cancel = Button::icon(
                element_id(&self.id, "cancel-button"),
                Icon::hero(&HeroIconAssets::new(), "x-mark").size(16.),
                self.text.cancel.clone(),
            )
            .small()
            .on_click(move |_, cx| {
                crate::released::ignore_released(this.update(cx, |this, cx| this.cancel(cx)));
            });
            div()
                .flex()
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
            div()
                .flex()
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
                palette.accent
            } else {
                palette.text_tertiary
            };
            self.hint_accessible().apply(
                div()
                    .id(element_id(&self.id, "hint"))
                    .max_w(px(256.))
                    .text_right()
                    .text_size(px(11.))
                    .line_height(px(16.))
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
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{Entity, KeyDownEvent, TestAppContext, VisualTestContext, actions};

    use super::*;
    use crate::controls::testing::click_selector;
    use crate::gallery::shortcut_recorder::sample_text;

    #[derive(Default)]
    struct FakeKeys {
        name: Cell<Option<&'static str>>,
        calls: RefCell<Vec<&'static str>>,
    }

    impl KeySource for FakeKeys {
        fn physical_code(&self) -> Option<u16> {
            None
        }
        fn physical_name(&self) -> Option<&'static str> {
            self.name.get()
        }
        fn pause_hotkeys(&self) {
            self.calls.borrow_mut().push("pause");
        }
        fn resume_hotkeys(&self) {
            self.calls.borrow_mut().push("resume");
        }
    }

    struct Harness {
        recorder: Entity<ShortcutRecorder>,
        keys: Rc<FakeKeys>,
        changes: Rc<RefCell<Vec<String>>>,
    }

    fn harness<'a>(
        cx: &'a mut TestAppContext,
        value: &str,
    ) -> (Harness, &'a mut VisualTestContext) {
        harness_with(cx, value, sample_text(), Some("Launcher"))
    }

    fn harness_with<'a>(
        cx: &'a mut TestAppContext,
        value: &str,
        text: RecorderText,
        label: Option<&'static str>,
    ) -> (Harness, &'a mut VisualTestContext) {
        let keys = Rc::new(FakeKeys::default());
        let changes = Rc::new(RefCell::new(Vec::new()));
        let source = keys.clone();
        let value = value.to_owned();
        let (recorder, window) = cx.add_window_view(move |window, cx| {
            let recorder = ShortcutRecorder::new("launcher", value, source, text, window, cx);
            match label {
                Some(label) => recorder.label(label),
                None => recorder,
            }
        });
        let sink = changes.clone();
        window.update(|window, cx| {
            let _ = window;
            cx.subscribe(&recorder, move |_, event: &ShortcutRecorderEvent, _| {
                let ShortcutRecorderEvent::Changed(accelerator) = event;
                sink.borrow_mut().push(accelerator.clone());
            })
            .detach();
        });
        (
            Harness {
                recorder,
                keys,
                changes,
            },
            window,
        )
    }

    fn key_down(cx: &mut VisualTestContext, harness: &Harness, name: &'static str, stroke: &str) {
        harness.keys.name.set(Some(name));
        cx.simulate_event(KeyDownEvent {
            keystroke: Keystroke::parse(stroke).expect("a valid keystroke"),
            is_held: false,
            prefer_character_input: false,
        });
    }

    fn start(cx: &mut VisualTestContext, harness: &Harness) {
        cx.update(|window, cx| {
            harness
                .recorder
                .update(cx, |this, cx| this.start(window, cx))
        });
        cx.run_until_parked();
    }

    fn caps(cx: &mut VisualTestContext, harness: &Harness) -> Vec<String> {
        cx.update(|_, cx| harness.recorder.read(cx).shown_caps())
    }

    fn recording(cx: &mut VisualTestContext, harness: &Harness) -> bool {
        cx.update(|_, cx| harness.recorder.read(cx).is_recording())
    }

    #[test]
    fn the_combo_is_spelled_out_for_a_reader() {
        assert_eq!(
            spoken_combo(
                &caps_of_accelerator("Control+Alt+Shift+Super+ArrowUp"),
                "not set"
            ),
            "Control Option Shift Command Up Arrow"
        );
        assert_eq!(
            spoken_combo(&caps_of_accelerator("Super+Space"), "not set"),
            "Command Space"
        );
        assert_eq!(
            spoken_combo(&caps_of_accelerator("Super+V"), "not set"),
            "Command V"
        );
        assert_eq!(spoken_combo::<String>(&[], "not set"), "not set");
    }

    #[test]
    fn the_change_button_is_named_after_its_shortcut() {
        assert_eq!(
            (sample_text().change_name)(Some("Global Shortcut"), "Command Space"),
            "Change shortcut: Global Shortcut, now Command Space"
        );
        assert_eq!(
            (sample_text().change_name)(None, "not set"),
            "Change shortcut, now not set"
        );
    }

    #[gpui::test]
    fn the_recorder_reads_as_a_labelled_value(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Super+Space");
        cx.update(|_, cx| {
            let recorder = harness.recorder.read(cx);
            assert_eq!(
                recorder.change_button_name(),
                "Change shortcut: Launcher, now Command Space"
            );
            assert_eq!(
                recorder.combo_accessible(),
                Accessible::labelled(Role::Group, "Launcher").valued("Command Space")
            );
        });
    }

    /// Wording that no part of the crate could produce by itself.
    fn german() -> RecorderText {
        RecorderText {
            hint_idle: "Halte eine Taste".into(),
            hint_rejected: "Das reicht nicht".into(),
            cancel: "Aufnahme abbrechen".into(),
            change_button: "Ändern".into(),
            waiting: "warte…".into(),
            group: "Kürzel".into(),
            not_set: "leer".into(),
            change_name: |label, combo| format!("Ändern {label:?}, jetzt {combo}"),
            committed: |combo| format!("Kürzel gesetzt: {combo}"),
        }
    }

    #[gpui::test]
    fn every_string_the_recorder_speaks_or_shows_comes_from_its_text(cx: &mut TestAppContext) {
        let (harness, cx) = harness_with(cx, "", german(), None);
        cx.update(|_, cx| {
            let recorder = harness.recorder.read(cx);
            assert_eq!(recorder.hint(), "Halte eine Taste");
            assert_eq!(recorder.change_button_name(), "Ändern None, jetzt leer");
            assert_eq!(
                recorder.combo_accessible(),
                Accessible::labelled(Role::Group, "Kürzel").valued("leer")
            );
        });

        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::shift());
        key_down(cx, &harness, "A", "shift-a");
        cx.update(|_, cx| {
            assert_eq!(harness.recorder.read(cx).hint(), "Das reicht nicht");
        });

        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "V", "cmd-v");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("cmd-v").expect("a valid keystroke"),
        });
        assert_eq!(
            announcement(cx, &harness).as_deref(),
            Some("Kürzel gesetzt: Command V")
        );
    }

    #[gpui::test]
    fn the_waiting_line_is_a_label_node_below_the_recorder(cx: &mut TestAppContext) {
        use gpui::{Element, accesskit::Node};

        let (harness, cx) = harness_with(cx, "", german(), None);
        cx.update(|_, cx| {
            let line = harness.recorder.read(cx).waiting_line();
            assert_eq!(Element::a11y_role(&line), Some(Role::Label));
            let mut node = Node::new(Role::Label);
            Element::write_a11y_info(&line, &mut node);
            assert_eq!(node.value(), Some("warte…"));
            assert_eq!(
                line.id(),
                Some(&ElementId::from((ElementId::from("launcher"), "waiting")))
            );
        });
    }

    #[gpui::test]
    fn recorders_with_different_ids_give_their_waiting_lines_different_ids(
        cx: &mut TestAppContext,
    ) {
        use gpui::AppContext as _;

        let (first, cx) = harness(cx, "");
        let second = cx.update(|window, cx| {
            let keys = first.keys.clone();
            cx.new(|cx| ShortcutRecorder::new("other", "", keys, sample_text(), window, cx))
        });
        cx.update(|_, cx| {
            let first = first.recorder.read(cx).waiting_line();
            let second = second.read(cx).waiting_line();
            assert_ne!(first.id(), second.id());
        });
    }

    #[gpui::test]
    fn the_waiting_line_is_drawn_while_a_recording_has_no_key_yet(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Super+Space");
        assert!(cx.debug_bounds("launcher-waiting").is_none());
        start(cx, &harness);
        assert!(cx.debug_bounds("launcher-waiting").is_some());
    }

    #[gpui::test]
    fn the_hint_line_is_a_status_that_carries_its_text(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.update(|_, cx| {
            let recorder = harness.recorder.read(cx);
            assert_eq!(
                recorder.hint_accessible(),
                Accessible::labelled(Role::Status, recorder.hint())
            );
        });
    }

    #[gpui::test]
    fn a_recorded_combo_is_announced_and_the_announcement_clears_on_the_next_start(
        cx: &mut TestAppContext,
    ) {
        let (harness, cx) = harness(cx, "Control+Space");
        assert_eq!(announcement(cx, &harness), None);
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "V", "cmd-v");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("cmd-v").expect("a valid keystroke"),
        });
        assert_eq!(
            announcement(cx, &harness).as_deref(),
            Some("Shortcut set to Command V")
        );
        start(cx, &harness);
        assert_eq!(announcement(cx, &harness), None);
    }

    fn announcement(cx: &mut VisualTestContext, harness: &Harness) -> Option<SharedString> {
        cx.update(|_, cx| harness.recorder.read(cx).announcement().cloned())
    }

    #[gpui::test]
    fn the_stored_value_shows_as_key_caps(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Alt+Space");
        assert_eq!(caps(cx, &harness), ["⌃", "⌥", "Space"]);
    }

    #[gpui::test]
    fn starting_pauses_the_hotkeys_and_listens(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        assert!(recording(cx, &harness));
        assert_eq!(*harness.keys.calls.borrow(), ["pause"]);
        assert!(caps(cx, &harness).is_empty());
    }

    #[gpui::test]
    fn starting_twice_pauses_once(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        start(cx, &harness);
        assert_eq!(*harness.keys.calls.borrow(), ["pause"]);
    }

    #[gpui::test]
    fn a_disabled_recorder_does_not_start(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        cx.update(|_, cx| {
            harness
                .recorder
                .update(cx, |this, cx| this.set_disabled(true, cx))
        });
        start(cx, &harness);
        assert!(!recording(cx, &harness));
        assert!(harness.keys.calls.borrow().is_empty());
    }

    #[gpui::test]
    fn disabling_ends_a_recording_and_resumes_the_hotkeys(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.update(|_, cx| {
            harness
                .recorder
                .update(cx, |this, cx| this.set_disabled(true, cx))
        });
        assert!(!recording(cx, &harness));
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn held_modifiers_preview_live(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        assert_eq!(caps(cx, &harness), ["⌘"]);
        cx.simulate_modifiers_change(gpui::Modifiers::command_shift());
        assert_eq!(caps(cx, &harness), ["⇧", "⌘"]);
    }

    #[gpui::test]
    fn modifiers_already_held_at_the_start_show_at_once(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        start(cx, &harness);
        assert_eq!(caps(cx, &harness), ["⌘"]);
    }

    fn key_up(cx: &mut VisualTestContext, stroke: &str) {
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse(stroke).expect("a valid keystroke"),
        });
    }

    #[gpui::test]
    fn a_combo_commits_at_the_key_down_before_any_key_up(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        cx.simulate_modifiers_change(gpui::Modifiers::command_shift());
        assert_eq!(caps(cx, &harness), ["⇧", "⌘"]);
        assert!(harness.changes.borrow().is_empty());

        key_down(cx, &harness, "Space", "cmd-shift-space");

        assert_eq!(*harness.changes.borrow(), ["Shift+Super+Space"]);
        assert!(!recording(cx, &harness));
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn releasing_the_key_first_finds_the_commit_already_made(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command_shift());
        key_down(cx, &harness, "Space", "cmd-shift-space");
        assert_eq!(*harness.changes.borrow(), ["Shift+Super+Space"]);

        key_up(cx, "cmd-shift-space");
        cx.simulate_modifiers_change(gpui::Modifiers::shift());
        cx.simulate_modifiers_change(gpui::Modifiers::none());

        assert_eq!(*harness.changes.borrow(), ["Shift+Super+Space"]);
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn a_rejected_key_keeps_the_recording_and_the_hotkeys_paused(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::shift());
        key_down(cx, &harness, "A", "shift-a");
        assert!(recording(cx, &harness));
        assert_eq!(*harness.keys.calls.borrow(), ["pause"]);
    }

    #[gpui::test]
    fn escape_after_a_commit_changes_nothing(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "K", "cmd-k");
        key_down(cx, &harness, "Escape", "escape");
        assert_eq!(*harness.changes.borrow(), ["Super+K"]);
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn a_function_key_alone_commits(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        key_down(cx, &harness, "F5", "f5");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("f5").expect("valid"),
        });
        assert_eq!(*harness.changes.borrow(), ["F5"]);
    }

    #[gpui::test]
    fn the_physical_key_names_the_combo_not_the_layout_character(cx: &mut TestAppContext) {
        // On a German layout the key at the US "Z" position prints "y".
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "Z", "cmd-y");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("cmd-y").expect("valid"),
        });
        assert_eq!(*harness.changes.borrow(), ["Super+Z"]);
    }

    #[gpui::test]
    fn shift_with_a_letter_is_rejected_and_the_recording_goes_on(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::shift());
        key_down(cx, &harness, "A", "shift-a");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("shift-a").expect("valid"),
        });
        assert!(harness.changes.borrow().is_empty());
        assert!(recording(cx, &harness));
        assert_eq!(
            cx.update(|_, cx| harness.recorder.read(cx).hint()),
            "Add ⌃, ⌥ or ⌘. Without one, the key would stop working in every other app."
        );
    }

    #[gpui::test]
    fn a_key_without_a_name_is_rejected(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        harness.keys.name.set(None);
        cx.simulate_event(KeyDownEvent {
            keystroke: Keystroke::parse("cmd-§").expect("valid"),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("cmd-§").expect("valid"),
        });
        assert!(harness.changes.borrow().is_empty());
        assert!(recording(cx, &harness));
    }

    #[gpui::test]
    fn escape_cancels_without_a_change(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        key_down(cx, &harness, "Escape", "escape");
        assert!(!recording(cx, &harness));
        assert!(harness.changes.borrow().is_empty());
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
        assert_eq!(caps(cx, &harness), ["⌃", "Space"]);
    }

    #[gpui::test]
    fn the_cancel_button_cancels(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        click_selector(cx, "launcher-cancel");
        assert!(!recording(cx, &harness));
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn the_change_button_starts_a_recording(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        click_selector(cx, "launcher-change");
        assert!(recording(cx, &harness));
    }

    fn focus_change(cx: &mut VisualTestContext, harness: &Harness) -> bool {
        let focused = cx.update(|window, cx| {
            harness
                .recorder
                .update(cx, |this, cx| this.focus_change(window, cx))
        });
        cx.run_until_parked();
        focused
    }

    #[gpui::test]
    fn focus_change_puts_focus_on_the_change_button(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");

        assert!(focus_change(cx, &harness));
        assert!(!recording(cx, &harness));

        // The key press reaches the button that has focus, which starts
        // the recording.
        crate::controls::testing::press(cx, "enter");
        assert!(recording(cx, &harness));
    }

    #[gpui::test]
    fn focus_change_ends_a_recording_first(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        assert!(recording(cx, &harness));

        assert!(focus_change(cx, &harness));

        assert!(!recording(cx, &harness), "the recording ended");
        crate::controls::testing::press(cx, "enter");
        assert!(
            recording(cx, &harness),
            "the Change button has focus and starts a new recording"
        );
    }

    #[gpui::test]
    fn a_disabled_recorder_takes_no_focus_and_says_so(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        cx.update(|_, cx| {
            harness
                .recorder
                .update(cx, |this, cx| this.set_disabled(true, cx))
        });
        cx.run_until_parked();

        assert!(!focus_change(cx, &harness));
    }

    #[gpui::test]
    fn losing_focus_cancels_the_recording(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        // Focus events reach listeners only in an active window.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        start(cx, &harness);
        cx.update(|window, cx| window.blur(cx));
        cx.refresh().expect("the window redraws");
        cx.run_until_parked();
        assert!(!recording(cx, &harness));
        assert_eq!(*harness.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn dropping_a_recording_recorder_resumes_the_hotkeys(cx: &mut TestAppContext) {
        let (harness, cx) = harness(cx, "Control+Space");
        start(cx, &harness);
        let keys = harness.keys.clone();
        drop(harness);
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        assert_eq!(*keys.calls.borrow(), ["pause", "resume"]);
    }

    actions!(recorder_test, [Fired]);

    #[gpui::test]
    fn app_bindings_do_not_fire_on_recorded_keys(cx: &mut TestAppContext) {
        let fired = Rc::new(Cell::new(0));
        cx.update(|cx| cx.bind_keys([gpui::KeyBinding::new("cmd-k", Fired, None)]));
        let (harness, cx) = harness(cx, "Control+Space");
        let count = fired.clone();
        cx.update(|_, cx| {
            cx.on_action(move |_: &Fired, _| count.set(count.get() + 1));
        });
        cx.simulate_keystrokes("cmd-k");
        assert_eq!(fired.get(), 1, "the binding works before recording");
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "K", "cmd-k");
        assert_eq!(fired.get(), 1, "the binding must not fire while recording");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("cmd-k").expect("valid"),
        });
        cx.simulate_keystrokes("cmd-k");
        assert_eq!(fired.get(), 2, "the binding works again afterwards");
    }

    #[gpui::test]
    fn the_committed_key_is_swallowed_until_it_is_released(cx: &mut TestAppContext) {
        let fired = Rc::new(Cell::new(0));
        cx.update(|cx| cx.bind_keys([gpui::KeyBinding::new("cmd-k", Fired, None)]));
        let (harness, cx) = harness(cx, "Control+Space");
        let count = fired.clone();
        cx.update(|_, cx| {
            cx.on_action(move |_: &Fired, _| count.set(count.get() + 1));
        });
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "K", "cmd-k");
        assert_eq!(*harness.changes.borrow(), ["Super+K"]);

        // The key is still down: its auto-repeats must not reach the app.
        cx.simulate_event(KeyDownEvent {
            keystroke: Keystroke::parse("cmd-k").expect("valid"),
            is_held: true,
            prefer_character_input: false,
        });
        assert_eq!(fired.get(), 0, "a repeat of the committed key is swallowed");
        assert_eq!(harness.changes.borrow().len(), 1);

        key_up(cx, "cmd-k");
        cx.simulate_keystrokes("cmd-k");
        assert_eq!(fired.get(), 1, "the binding works again after the release");
    }

    #[gpui::test]
    fn another_key_after_a_commit_ends_the_swallowing(cx: &mut TestAppContext) {
        let fired = Rc::new(Cell::new(0));
        cx.update(|cx| cx.bind_keys([gpui::KeyBinding::new("cmd-j", Fired, None)]));
        let (harness, cx) = harness(cx, "Control+Space");
        let count = fired.clone();
        cx.update(|_, cx| {
            cx.on_action(move |_: &Fired, _| count.set(count.get() + 1));
        });
        start(cx, &harness);
        cx.simulate_modifiers_change(gpui::Modifiers::command());
        key_down(cx, &harness, "K", "cmd-k");
        // The key-up of K never arrives, and the person goes on to Cmd+J.
        cx.simulate_keystrokes("cmd-j");
        assert_eq!(fired.get(), 1);
    }
}
