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

use gpui::{
    App, AppContext as _, Context, Div, ElementId, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Stateful, Styled as _, Subscription, Window, div, px,
};
use serde_json::Value;
use torchsnap_core::shortcuts::ShortcutProblem;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::shortcut_recorder::{
    KeySource, RecorderText, ShortcutRecorder, ShortcutRecorderEvent,
};
use torchsnap_ui::theme;

use crate::models::settings::{SettingChanged, SettingsModel, SettingsSaveFailed, SettingsSaved};
use crate::models::shortcuts::ShortcutsModel;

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
                .text_size(px(12.))
                .text_color(palette.error)
        };
        let problem = self.shown_problem(cx).map(|text| note("problem", text));
        let save_error = self
            .save_error
            .as_ref()
            .map(|error| note("save-error", error.to_string()));

        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(16.))
                    .children(self.show_label.then(|| {
                        selectable(
                            &self.id,
                            "label",
                            div()
                                .text_size(px(14.))
                                .text_color(palette.text_primary)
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
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;
    use torchsnap_core::error::SharedError;

    use gpui::{
        Element, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext,
        accesskit::Node,
    };
    use serde_json::json;

    use torchsnap_ui::a11y::Role;

    use super::*;
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::shortcuts::{FakeShortcuts, shortcuts_model};

    const KEY: &str = "shortcut.open-clipboard";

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

    struct Rig {
        section: Entity<ShortcutSection>,
        settings_model: Entity<SettingsModel>,
        settings: Arc<FakeSettings>,
        shortcuts: Arc<FakeShortcuts>,
        keys: Rc<FakeKeys>,
    }

    fn rig<'a>(
        stored: &[(&'static str, serde_json::Value)],
        problems: &[(&'static str, ShortcutProblem)],
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        rig_labelled("Open clipboard", stored, problems, cx)
    }

    fn rig_hidden_label<'a>(
        label: &'static str,
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        rig_with(label, false, &[], &[], cx)
    }

    fn rig_labelled<'a>(
        label: &'static str,
        stored: &[(&'static str, serde_json::Value)],
        problems: &[(&'static str, ShortcutProblem)],
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        rig_with(label, true, stored, problems, cx)
    }

    fn rig_with<'a>(
        label: &'static str,
        show_label: bool,
        stored: &[(&'static str, serde_json::Value)],
        problems: &[(&'static str, ShortcutProblem)],
        cx: &'a mut TestAppContext,
    ) -> (Rig, &'a mut VisualTestContext) {
        let settings = FakeSettings::new(stored.iter().cloned());
        let shortcuts = FakeShortcuts::new(problems.iter().cloned());
        let keys = Rc::new(FakeKeys::default());
        let (settings_entity, shortcuts_entity) = cx.update(|cx| {
            (
                settings_model(settings.clone(), cx),
                shortcuts_model(shortcuts.clone(), cx),
            )
        });
        let source = keys.clone();
        let for_section = settings_entity.clone();
        let (section, window) = cx.add_window_view(move |window, cx| {
            ShortcutSection::new(
                ShortcutSpec {
                    id: "clip".into(),
                    label: label.into(),
                    show_label,
                    settings_key: KEY.to_owned(),
                },
                source,
                for_section,
                shortcuts_entity,
                window,
                cx,
            )
        });
        window.run_until_parked();
        (
            Rig {
                section,
                settings_model: settings_entity,
                settings,
                shortcuts,
                keys,
            },
            window,
        )
    }

    impl Rig {
        fn caps(&self, cx: &mut VisualTestContext) -> Vec<String> {
            cx.update(|_, cx| {
                let recorder = self.section.read(cx).recorder.clone();
                recorder.read(cx).shown_caps()
            })
        }

        fn problem(&self, cx: &mut VisualTestContext) -> Option<String> {
            cx.update(|_, cx| self.section.read(cx).shown_problem(cx))
        }

        /// Records `Cmd+Shift+K` through the real recorder.
        fn record(&self, cx: &mut VisualTestContext) {
            cx.update(|window, cx| {
                let recorder = self.section.read(cx).recorder.clone();
                recorder.update(cx, |recorder, cx| recorder.start(window, cx));
            });
            cx.run_until_parked();
            cx.simulate_modifiers_change(Modifiers::command_shift());
            self.keys.name.set(Some("K"));
            cx.simulate_event(KeyDownEvent {
                keystroke: Keystroke::parse("cmd-shift-k").expect("valid"),
                is_held: false,
                prefer_character_input: false,
            });
            cx.simulate_event(KeyUpEvent {
                keystroke: Keystroke::parse("cmd-shift-k").expect("valid"),
            });
            cx.run_until_parked();
        }

        fn settle(cx: &mut VisualTestContext) {
            cx.executor()
                .advance_clock(crate::models::settings::QUIET_PERIOD);
            cx.run_until_parked();
        }
    }

    // =========================================================
    // The sentences
    // =========================================================

    #[test]
    fn every_problem_kind_has_its_sentence() {
        assert_eq!(
            problem_sentence(&ShortcutProblem::Missing),
            "No shortcut is set. Record one to use it."
        );
        assert_eq!(
            problem_sentence(&ShortcutProblem::Invalid {
                combo: "Hyper+Q".to_owned()
            }),
            "\"Hyper+Q\" is not a valid shortcut. Record a new one."
        );
        assert_eq!(
            problem_sentence(&ShortcutProblem::TakenBy {
                label: "Launcher".to_owned()
            }),
            "Already used by \"Launcher\". Record a different shortcut."
        );
        assert_eq!(
            problem_sentence(&ShortcutProblem::Rejected {
                error: SharedError::msg("already registered")
            }),
            "The system did not accept this shortcut, so it does not work. \
             Another app may already use it. (already registered)"
        );
    }

    // =========================================================
    // Showing and writing the combo
    // =========================================================

    #[gpui::test]
    fn the_section_focuses_the_change_button_of_its_recorder(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Alt+Space"))], &[], cx);
        let focused = cx.update(|window, cx| {
            let section = rig.section.clone();
            section.update(cx, |section, cx| section.focus_change(window, cx))
        });
        cx.run_until_parked();
        assert!(focused);

        // A key press reaches the Change button, which starts a recording.
        let keystroke = Keystroke::parse("enter").expect("valid");
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        cx.run_until_parked();
        assert!(cx.update(|_, cx| rig.section.read(cx).is_recording(cx)));
    }

    #[gpui::test]
    fn the_change_button_names_the_shortcut_of_its_row(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Alt+Space"))], &[], cx);
        let name = cx.update(|_, cx| {
            let recorder = rig.section.read(cx).recorder.clone();
            recorder.read(cx).change_button_name()
        });
        assert_eq!(
            name,
            "Change shortcut: Open clipboard, now Control Option Space"
        );
    }

    #[gpui::test]
    fn the_stored_combo_shows_as_key_caps(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Alt+Space"))], &[], cx);
        assert_eq!(rig.caps(cx), ["⌃", "⌥", "Space"]);
    }

    #[gpui::test]
    fn a_recorded_combo_shows_at_once_and_is_stored_after_the_quiet_period(
        cx: &mut TestAppContext,
    ) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);

        rig.record(cx);

        assert_eq!(rig.caps(cx), ["⇧", "⌘", "K"]);
        assert_eq!(
            rig.settings.stored(KEY),
            Some(json!("Control+Space")),
            "the store waits for the quiet period"
        );
        Rig::settle(cx);
        assert_eq!(rig.settings.stored(KEY), Some(json!("Shift+Super+K")));
        assert_eq!(*rig.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn a_change_from_elsewhere_reaches_the_recorder(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        rig.settings.foreign_change(KEY, json!("Alt+K"));
        cx.run_until_parked();
        assert_eq!(rig.caps(cx), ["⌥", "K"]);
    }

    #[gpui::test]
    fn a_change_of_another_key_leaves_the_recorder_alone(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        rig.settings
            .foreign_change("globalShortcut", json!("Alt+K"));
        cx.run_until_parked();
        assert_eq!(rig.caps(cx), ["⌃", "Space"]);
    }

    #[gpui::test]
    fn a_failed_save_shows_under_the_row_until_the_next_recording(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        rig.settings.fail_saves();

        rig.record(cx);
        Rig::settle(cx);
        cx.update(|_, cx| {
            assert_eq!(
                rig.section.read(cx).save_error(),
                Some("Could not save the settings")
            );
        });
        assert!(cx.debug_bounds("clip-save-error-slot").is_some());

        rig.record(cx);
        cx.update(|_, cx| assert_eq!(rig.section.read(cx).save_error(), None));
        assert!(cx.debug_bounds("clip-save-error-slot").is_none());
    }

    #[gpui::test]
    fn the_row_message_ends_when_a_later_save_succeeds(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        rig.settings.fail_saves();
        rig.record(cx);
        Rig::settle(cx);
        cx.update(|_, cx| assert!(rig.section.read(cx).save_error().is_some()));
        rig.settings.heal_saves();

        rig.settings_model.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("off"), cx);
        });
        Rig::settle(cx);

        cx.update(|_, cx| assert_eq!(rig.section.read(cx).save_error(), None));
        assert!(cx.debug_bounds("clip-save-error-slot").is_none());
    }

    #[gpui::test]
    fn a_failed_save_of_another_key_shows_nothing_on_the_row(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        rig.settings.fail_saves();
        rig.settings_model.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("off"), cx);
        });
        Rig::settle(cx);
        cx.update(|_, cx| assert_eq!(rig.section.read(cx).save_error(), None));
    }

    #[gpui::test]
    fn a_missing_shortcut_shows_its_note_and_no_blank_cap(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[], &[(KEY, ShortcutProblem::Missing)], cx);
        assert!(rig.caps(cx).is_empty());
        assert!(cx.debug_bounds("clip-problem-slot").is_some());
    }

    #[gpui::test]
    fn a_save_failure_before_any_recording_shows_nothing(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[], &[], cx);
        rig.settings.fail_saves();
        rig.settings.foreign_change("mascotMode", json!("off"));
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(rig.section.read(cx).save_error(), None));
    }

    #[gpui::test]
    fn a_disabled_row_does_not_record_and_a_recording_stops(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        cx.update(|window, cx| {
            let recorder = rig.section.read(cx).recorder.clone();
            recorder.update(cx, |recorder, cx| recorder.start(window, cx));
            rig.section
                .update(cx, |section, cx| section.set_disabled(true, cx));
            assert!(!recorder.read(cx).is_recording());
            recorder.update(cx, |recorder, cx| recorder.start(window, cx));
            assert!(!recorder.read(cx).is_recording());
        });
        assert_eq!(*rig.keys.calls.borrow(), ["pause", "resume"]);
    }

    #[gpui::test]
    fn a_label_is_drawn(cx: &mut TestAppContext) {
        let (_, cx) = rig_labelled("Open clipboard", &[], &[], cx);
        assert!(cx.debug_bounds("clip-label").is_some());
    }

    #[gpui::test]
    fn a_hidden_label_still_names_the_recorder(cx: &mut TestAppContext) {
        let (rig, cx) = rig_hidden_label("Open clipboard", cx);
        assert!(cx.debug_bounds("clip-label").is_none());
        let name = cx.update(|_, cx| rig.section.read(cx).change_button_name(cx));
        assert_eq!(name, "Change shortcut: Open clipboard, now not set");
    }

    // =========================================================
    // The problem note
    // =========================================================

    #[test]
    fn a_note_is_an_alert_named_by_its_text() {
        let note = note_line(&"clip".into(), "problem", "Taken by Launcher".to_owned());
        assert_eq!(Element::a11y_role(&note), Some(Role::Alert));
        let mut node = Node::new(Role::Alert);
        Element::write_a11y_info(&note, &mut node);
        assert_eq!(node.label(), Some("Taken by Launcher"));
        assert_eq!(Element::id(&note), Some(ElementId::from("clip-problem")));
    }

    #[gpui::test]
    fn no_problem_renders_no_note(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[(KEY, json!("Control+Space"))], &[], cx);
        assert_eq!(rig.problem(cx), None);
        assert!(cx.debug_bounds("clip-problem-slot").is_none());
    }

    #[gpui::test]
    fn each_problem_kind_renders_its_note(cx: &mut TestAppContext) {
        let kinds = [
            ShortcutProblem::Missing,
            ShortcutProblem::Invalid {
                combo: "Hyper+Q".to_owned(),
            },
            ShortcutProblem::TakenBy {
                label: "Launcher".to_owned(),
            },
            ShortcutProblem::Rejected {
                error: SharedError::msg("already registered"),
            },
        ];
        let (rig, cx) = rig(&[], &[], cx);
        for kind in kinds {
            let expected = problem_sentence(&kind);
            rig.shortcuts.replace([(KEY, kind)]);
            cx.run_until_parked();
            assert_eq!(rig.problem(cx), Some(expected));
            assert!(cx.debug_bounds("clip-problem-slot").is_some());
        }
    }

    #[gpui::test]
    fn the_note_goes_when_the_problem_is_fixed(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[], &[(KEY, ShortcutProblem::Missing)], cx);
        assert!(cx.debug_bounds("clip-problem-slot").is_some());

        rig.shortcuts.replace([]);
        cx.run_until_parked();

        assert_eq!(rig.problem(cx), None);
        assert!(cx.debug_bounds("clip-problem-slot").is_none());
    }

    #[gpui::test]
    fn another_keys_problem_is_not_shown(cx: &mut TestAppContext) {
        let (rig, cx) = rig(&[], &[("globalShortcut", ShortcutProblem::Missing)], cx);
        assert_eq!(rig.problem(cx), None);
    }
}
