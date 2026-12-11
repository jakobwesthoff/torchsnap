// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use torchsnap_base::error::SharedError;

use gpui::{
    Element, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext,
    accesskit::Node,
};
use serde_json::json;

use torchsnap_ui::a11y::Role;
use torchsnap_ui::keys::PhysicalKey;

use super::*;
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::{FakeShortcuts, shortcuts_model};

const KEY: &str = "shortcut.open-clipboard";

#[derive(Default)]
struct FakeKeys {
    key: Cell<Option<PhysicalKey>>,
    calls: RefCell<Vec<&'static str>>,
}

impl KeySource for FakeKeys {
    fn physical_code(&self) -> Option<u16> {
        None
    }
    fn physical_key(&self) -> Option<PhysicalKey> {
        self.key.get()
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
        self.keys.key.set(Some(PhysicalKey::Letter('K')));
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
fn a_recorded_combo_shows_at_once_and_is_stored_after_the_quiet_period(cx: &mut TestAppContext) {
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
        .foreign_change("global_shortcut", json!("Alt+K"));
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
        settings.set_raw("mascot_mode", json!("off"), cx);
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
        settings.set_raw("mascot_mode", json!("off"), cx);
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
    rig.settings.foreign_change("mascot_mode", json!("off"));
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
    let (rig, cx) = rig(&[], &[("global_shortcut", ShortcutProblem::Missing)], cx);
    assert_eq!(rig.problem(cx), None);
}
