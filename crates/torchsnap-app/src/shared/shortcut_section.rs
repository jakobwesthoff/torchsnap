// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcut row of settings and welcome: a label, the recorder, and
//! below them the reason the shortcut does not work, if it does not.
//!
//! The combo lives in `SettingsModel` under `settings_key`; the row writes
//! a recorded combo there and shows whatever the model holds, so a change
//! from elsewhere (a reload of `settings.json`) reaches the recorder too.
//! The problem comes from `ShortcutsModel` and is shown only for the
//! row's own key.

use std::rc::Rc;
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    App, AppContext as _, Context, Div, ElementId, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Stateful, Styled as _, Subscription, Window, div, px,
};
use serde_json::Value;
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::shortcut_recorder::{
    KeySource, RecorderText, ShortcutRecorder, ShortcutRecorderEvent,
};
use torchsnap_ui::theme;

use crate::models::settings::{SettingChanged, SettingsModel, SettingsSaveFailed, SettingsSaved};
use crate::models::shortcuts::ShortcutsModel;

/// How to open the launcher where the app registers no global shortcut
/// (`Features::global_shortcut`): a shortcut of the desktop runs the
/// executable, and a second start toggles the launcher. Settings and
/// welcome show it in place of the recorder.
pub const DESKTOP_SHORTCUT: &str = "Add a custom shortcut in your desktop's keyboard settings \
    that runs torchsnap. The shortcut opens the launcher, and pressing it again closes it.";

/// How to give a gadget's shortcut a key where the app registers no global
/// shortcut: a shortcut of the desktop runs `command`. The gadget's page
/// shows it in place of the recorder.
pub fn desktop_command(command: &str) -> String {
    format!(
        "Add a custom shortcut in your desktop's keyboard settings that runs this command: \
         {command}"
    )
}

/// The wording of every shortcut recorder: what a recording asks for and
/// how the recorder names itself to a screen reader.
pub fn recorder_text() -> RecorderText {
    RecorderText {
        hint_idle: "Hold ⌃, ⌥ or ⌘ and press a key. F-keys work on their own. Esc cancels.".into(),
        hint_rejected: "Add ⌃, ⌥ or ⌘. Without one, the key would stop working in every other app."
            .into(),
        cancel: "Cancel shortcut recording".into(),
        change_button: "Change".into(),
        waiting: "waiting…".into(),
        group: "Shortcut".into(),
        not_set: "not set".into(),
        change_name: |label, combo| match label {
            Some(label) => format!("Change shortcut: {label}, now {combo}"),
            None => format!("Change shortcut, now {combo}"),
        },
        committed: |combo| format!("Shortcut set to {combo}"),
    }
}

/// The sentence under the row for a shortcut that is not registered.
pub fn problem_sentence(problem: &ShortcutProblem) -> String {
    match problem {
        ShortcutProblem::Missing => "No shortcut is set. Record one to use it.".to_owned(),
        ShortcutProblem::Invalid { combo } => {
            format!("\"{combo}\" is not a valid shortcut. Record a new one.")
        }
        ShortcutProblem::TakenBy { label } => {
            format!("Already used by \"{label}\". Record a different shortcut.")
        }
        ShortcutProblem::Rejected { error } => format!(
            "The system did not accept this shortcut, so it does not work. \
             Another app may already use it. ({error})"
        ),
    }
}

/// Which shortcut a row shows.
pub struct ShortcutSpec {
    /// Prefixes the ids of the row's parts, so it must be unique in the
    /// window.
    pub id: SharedString,
    /// Names the recorder for assistive technology, and is drawn when
    /// `show_label` is set.
    pub label: SharedString,
    /// False when the surrounding row already shows the label, so the
    /// section draws none but the recorder keeps the name.
    pub show_label: bool,
    /// The settings key that stores the combo, which is also the key
    /// `ShortcutsModel` reports problems under.
    pub settings_key: String,
}

pub struct ShortcutSection {
    id: SharedString,
    label: SharedString,
    show_label: bool,
    settings_key: String,
    recorder: Entity<ShortcutRecorder>,
    settings: Entity<SettingsModel>,
    shortcuts: Entity<ShortcutsModel>,
    save_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl ShortcutSection {
    pub fn new(
        spec: ShortcutSpec,
        key_source: Rc<dyn KeySource>,
        settings: Entity<SettingsModel>,
        shortcuts: Entity<ShortcutsModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ShortcutSpec {
            id,
            label,
            show_label,
            settings_key,
        } = spec;
        let stored = stored_combo(settings.read(cx), &settings_key);
        let recorder = cx.new(|cx| {
            ShortcutRecorder::new(id.clone(), stored, key_source, recorder_text(), window, cx)
                .label(label.clone())
        });

        let _subscriptions = vec![
            cx.subscribe(&recorder, |this, _, event: &ShortcutRecorderEvent, cx| {
                let ShortcutRecorderEvent::Changed(combo) = event;
                this.write(combo.clone(), cx);
            }),
            cx.subscribe(&settings, |this, _, event: &SettingChanged, cx| {
                if event.key == this.settings_key {
                    this.show_stored(cx);
                }
            }),
            cx.subscribe(&settings, |this, _, event: &SettingsSaveFailed, cx| {
                if event.keys.contains(&this.settings_key) {
                    this.save_error = Some(event.error.message.clone().into());
                    cx.notify();
                }
            }),
            // A later save writes the whole store, this row's combo too.
            cx.subscribe(&settings, |this, _, _: &SettingsSaved, cx| {
                if this.save_error.take().is_some() {
                    cx.notify();
                }
            }),
            cx.observe(&shortcuts, |_, _, cx| cx.notify()),
        ];

        Self {
            id,
            label,
            show_label,
            settings_key,
            recorder,
            settings,
            shortcuts,
            save_error: None,
            _subscriptions,
        }
    }

    /// A disabled row cannot record; one that records stops. For the row
    /// of a gadget that is switched off.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.recorder
            .update(cx, |recorder, cx| recorder.set_disabled(disabled, cx));
    }

    /// The accessible name of the button that starts a recording.
    pub fn change_button_name(&self, cx: &App) -> String {
        self.recorder.read(cx).change_button_name()
    }

    /// The sentence under the row, if the shortcut has a problem.
    pub fn shown_problem(&self, cx: &App) -> Option<String> {
        self.shortcuts
            .read(cx)
            .problem(&self.settings_key)
            .map(problem_sentence)
    }

    /// Puts keyboard focus on the recorder's Change button, ending a
    /// recording first. Returns whether the button takes focus: a disabled
    /// row's does not.
    pub fn focus_change(&self, window: &mut Window, cx: &mut App) -> bool {
        self.recorder
            .update(cx, |recorder, cx| recorder.focus_change(window, cx))
    }

    #[cfg(test)]
    pub fn is_recording(&self, cx: &App) -> bool {
        self.recorder.read(cx).is_recording()
    }

    /// Why the last save that carried this row's combo failed, until the
    /// next recording or a save that succeeds.
    pub fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }

    fn write(&mut self, combo: String, cx: &mut Context<Self>) {
        self.save_error = None;
        self.settings.update(cx, |settings, cx| {
            settings.set_raw(&self.settings_key, Value::String(combo), cx);
        });
        self.show_stored(cx);
    }

    fn show_stored(&mut self, cx: &mut Context<Self>) {
        let stored = stored_combo(self.settings.read(cx), &self.settings_key);
        self.recorder
            .update(cx, |recorder, cx| recorder.set_value(stored, cx));
        cx.notify();
    }
}

/// The combo under `key`; empty when unset or not a string, which the
/// recorder shows as no keys.
fn stored_combo(settings: &SettingsModel, key: &str) -> String {
    settings
        .get_raw(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Wraps `element` so a test finds it under the debug selector
/// `<id>-<part>`.
fn selectable(id: &SharedString, part: &str, element: impl IntoElement) -> impl IntoElement {
    torchsnap_ui::layout::selectable(format!("{id}-{part}"), element)
}

/// A problem or save error below the recorder, as an alert named by its
/// text. `part` keeps the id unique within the section.
fn note_line(id: &SharedString, part: &str, text: String) -> Stateful<Div> {
    a11y_text::alert(
        ElementId::from(SharedString::from(format!("{id}-{part}"))),
        text,
    )
}

impl Render for ShortcutSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let note = |part: &str, text: String| {
            note_line(&self.id, part, text)
                .text_scale_size(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.danger_text)
        };
        let problem = self.shown_problem(cx).map(|text| note("problem", text));
        let save_error = self
            .save_error
            .as_ref()
            .map(|error| note("save-error", error.to_string()));

        v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap(px(16.))
                    .children(self.show_label.then(|| {
                        selectable(
                            &self.id,
                            "label",
                            div()
                                .text_scale_size(TextSize::Base, &torchsnap_ui::theme::metrics(cx))
                                .text_color(palette.text)
                                .child(self.label.clone()),
                        )
                    }))
                    .child(self.recorder.clone()),
            )
            .children(problem.map(|note| selectable(&self.id, "problem-slot", note)))
            .children(save_error.map(|note| selectable(&self.id, "save-error-slot", note)))
    }
}

#[cfg(test)]
#[path = "shortcut_section_tests.rs"]
mod tests;
