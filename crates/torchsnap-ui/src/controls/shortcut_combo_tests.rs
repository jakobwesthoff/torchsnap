// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CONTROL;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers {
    command: true,
    shift: true,
    ..NONE
};

fn key(name: &str) -> PhysicalKey {
    PhysicalKey::from_name(name).unwrap_or_else(|| panic!("{name} names a key"))
}

fn combo(modifiers: Modifiers, name: &str) -> Combo {
    Combo::new(modifiers, key(name))
}

fn key_down(modifiers: Modifiers, name: &str) -> Input {
    Input::KeyDown {
        modifiers,
        key: Some(key(name)),
    }
}

fn recording() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.handle(Input::Start);
    recorder
}

// ----- the state machine -----

#[test]
fn a_new_recorder_is_idle_and_ignores_everything() {
    let mut recorder = Recorder::new();
    assert!(!recorder.is_recording());
    for input in [
        Input::Modifiers(CMD),
        key_down(CMD, "K"),
        Input::KeyUp,
        Input::Cancel,
    ] {
        assert_eq!(recorder.handle(input), Effect::None);
        assert_eq!(recorder.state(), &State::Idle);
    }
}

#[test]
fn start_begins_recording_with_nothing_held() {
    let recorder = recording();
    assert!(recorder.is_recording());
    assert_eq!(
        recorder.state(),
        &State::Recording {
            held: NONE,
            key: None,
            rejected: false
        }
    );
    assert!(recorder.preview_caps().is_empty());
    assert_eq!(recorder.hint(), HintKind::Idle);
}

#[test]
fn starting_again_resets_a_rejection() {
    let mut recorder = recording();
    recorder.handle(key_down(NONE, "A"));
    recorder.handle(Input::Start);
    assert_eq!(recorder.hint(), HintKind::Idle);
}

#[test]
fn held_modifiers_show_live_in_menu_order() {
    let mut recorder = recording();
    recorder.handle(Input::Modifiers(CMD));
    assert_eq!(recorder.preview_caps(), ["⌘"]);
    recorder.handle(Input::Modifiers(CMD_SHIFT));
    assert_eq!(recorder.preview_caps(), ["⇧", "⌘"]);
    recorder.handle(Input::Modifiers(NONE));
    assert!(recorder.preview_caps().is_empty());
    assert!(recorder.is_recording());
}

#[test]
fn the_preview_is_said_in_the_words_of_its_caps() {
    let mut recorder = Recorder::new();
    assert_eq!(recorder.preview_spoken(), "");
    recorder.handle(Input::Start);
    assert_eq!(recorder.preview_spoken(), "");
    recorder.handle(Input::Modifiers(CMD_SHIFT));
    assert_eq!(recorder.preview_spoken(), "Shift Command");
    recorder.handle(key_down(SHIFT, "A"));
    assert_eq!(recorder.preview_caps(), ["⇧", "A"]);
    assert_eq!(recorder.preview_spoken(), "Shift A");
}

#[test]
fn modifiers_alone_never_commit_or_reject() {
    let mut recorder = recording();
    for held in [CMD, CMD_SHIFT, CTRL, NONE] {
        assert_eq!(recorder.handle(Input::Modifiers(held)), Effect::None);
    }
    assert_eq!(recorder.hint(), HintKind::Idle);
}

#[test]
fn a_system_combo_that_never_arrives_leaves_the_recorder_listening() {
    // Cmd+Space is taken by the system: only the modifiers come through.
    let mut recorder = recording();
    recorder.handle(Input::Modifiers(CMD));
    assert_eq!(recorder.handle(Input::Modifiers(NONE)), Effect::None);
    assert_eq!(recorder.hint(), HintKind::Idle);
    assert!(recorder.is_recording());
}

#[test]
fn a_complete_key_down_commits_at_once() {
    let mut recorder = recording();
    assert_eq!(recorder.handle(Input::Modifiers(CMD_SHIFT)), Effect::None);
    assert_eq!(
        recorder.handle(key_down(CMD_SHIFT, "Space")),
        Effect::Commit(combo(CMD_SHIFT, "Space"))
    );
    assert!(!recorder.is_recording());
}

#[test]
fn a_function_key_alone_commits_on_key_down() {
    let mut recorder = recording();
    assert_eq!(
        recorder.handle(key_down(NONE, "F5")),
        Effect::Commit(combo(NONE, "F5"))
    );
}

#[test]
fn the_key_up_and_modifier_release_after_a_commit_reach_an_idle_recorder() {
    let mut recorder = recording();
    recorder.handle(key_down(CMD, "K"));
    assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
    assert_eq!(recorder.handle(Input::Modifiers(NONE)), Effect::None);
    assert_eq!(recorder.state(), &State::Idle);
}

#[test]
fn a_key_up_without_a_complete_key_down_does_nothing() {
    let mut recorder = recording();
    recorder.handle(Input::Modifiers(CMD));
    assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
    assert!(recorder.is_recording());
}

#[test]
fn shift_with_a_letter_is_rejected_and_keeps_listening() {
    let mut recorder = recording();
    recorder.handle(Input::Modifiers(SHIFT));
    assert_eq!(recorder.handle(key_down(SHIFT, "A")), Effect::None);
    assert_eq!(recorder.hint(), HintKind::Rejected);
    assert_eq!(recorder.preview_caps(), ["⇧", "A"]);
    assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
    assert!(recorder.is_recording());
    assert_eq!(recorder.hint(), HintKind::Rejected);
}

#[test]
fn releasing_a_rejected_key_returns_the_preview_to_the_held_modifiers() {
    let mut recorder = recording();
    recorder.handle(Input::Modifiers(SHIFT));
    recorder.handle(key_down(SHIFT, "A"));
    recorder.handle(Input::KeyUp);
    assert_eq!(recorder.preview_caps(), ["⇧"]);
}

#[test]
fn a_plain_key_is_rejected() {
    let mut recorder = recording();
    assert_eq!(recorder.handle(key_down(NONE, "A")), Effect::None);
    assert_eq!(recorder.hint(), HintKind::Rejected);
}

#[test]
fn a_key_no_shortcut_can_use_is_rejected_even_with_cmd() {
    let mut recorder = recording();
    let input = Input::KeyDown {
        modifiers: CMD,
        key: None,
    };
    assert_eq!(recorder.handle(input), Effect::None);
    assert_eq!(recorder.hint(), HintKind::Rejected);
    assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
}

#[test]
fn a_valid_combo_after_a_rejection_still_commits() {
    let mut recorder = recording();
    recorder.handle(key_down(SHIFT, "A"));
    recorder.handle(Input::KeyUp);
    assert_eq!(
        recorder.handle(key_down(CMD, "K")),
        Effect::Commit(combo(CMD, "K"))
    );
}

#[test]
fn cancel_ends_a_recording() {
    let mut recorder = recording();
    recorder.handle(Input::Modifiers(CMD));
    assert_eq!(recorder.handle(Input::Cancel), Effect::Cancelled);
    assert_eq!(recorder.state(), &State::Idle);
}

#[test]
fn nothing_commits_after_the_recording_ended() {
    let mut recorder = recording();
    recorder.handle(Input::Cancel);
    assert_eq!(recorder.handle(key_down(CMD, "K")), Effect::None);
    assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
}
