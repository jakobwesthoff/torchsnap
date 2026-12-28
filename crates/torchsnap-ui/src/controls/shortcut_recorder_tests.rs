// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{Entity, KeyDownEvent, TestAppContext, VisualTestContext, actions};

use super::*;
use crate::controls::testing::click_selector;
use crate::test_support::sample_recorder_text as sample_text;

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

struct Harness {
    recorder: Entity<ShortcutRecorder>,
    keys: Rc<FakeKeys>,
    changes: Rc<RefCell<Vec<String>>>,
}

fn harness<'a>(cx: &'a mut TestAppContext, value: &str) -> (Harness, &'a mut VisualTestContext) {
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
    let key = PhysicalKey::from_name(name).unwrap_or_else(|| panic!("{name} names a key"));
    harness.keys.key.set(Some(key));
    cx.simulate_event(KeyDownEvent {
        keystroke: crate::keys::parse_keystroke(stroke).expect("a valid keystroke"),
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
        spoken_of_accelerator("Control+Alt+Shift+Super+ArrowUp"),
        "Control Option Shift Command Up Arrow"
    );
    assert_eq!(spoken_of_accelerator("Super+Space"), "Command Space");
    assert_eq!(spoken_of_accelerator("Super+V"), "Command V");
    assert_eq!(spoken_of_accelerator(""), "");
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
fn recorders_with_different_ids_give_their_waiting_lines_different_ids(cx: &mut TestAppContext) {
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
fn disabling_a_disabled_recorder_again_does_not_redraw(cx: &mut TestAppContext) {
    let (harness, cx) = harness(cx, "Control+Space");
    let redraws = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = redraws.clone();
    let _subscription = cx.update(|_, cx| {
        cx.observe(&harness.recorder, move |_, _| {
            counter.set(counter.get() + 1)
        })
    });
    let set_disabled = |cx: &mut VisualTestContext, disabled| {
        cx.update(|_, cx| {
            harness
                .recorder
                .update(cx, |this, cx| this.set_disabled(disabled, cx))
        });
    };
    set_disabled(cx, false);
    assert_eq!(redraws.get(), 0);
    set_disabled(cx, true);
    set_disabled(cx, true);
    assert_eq!(redraws.get(), 1);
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
        keystroke: crate::keys::parse_keystroke(stroke).expect("a valid keystroke"),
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
    harness.keys.key.set(None);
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
