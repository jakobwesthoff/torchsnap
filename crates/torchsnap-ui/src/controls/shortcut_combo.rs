// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules and the state machine behind the shortcut recorder, free of
//! GPUI so every transition is a plain test.
//!
//! A recorded combination becomes a system-wide accelerator, so it must
//! not swallow ordinary typing: it needs Ctrl, Alt or Cmd plus a
//! non-modifier key, or an F-key alone. Shift does not count, since
//! Shift+letter is how capitals are typed. The stored string is what
//! `global_hotkey::hotkey::HotKey::from_str` parses.

use crate::keys::{Combo, Modifiers, caps};

/// Which line the recorder shows below itself. The wording belongs to the
/// owner of the widget (see `RecorderText`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintKind {
    /// How to record a shortcut.
    Idle,
    /// Why the last key was not accepted.
    Rejected,
}

/// Where a recording stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    /// Listening. `held` is what the modifier preview shows, `key` the
    /// non-modifier key that is down without making a complete combo.
    /// `rejected` turns the hint into an explanation and stays until the
    /// recording ends.
    Recording {
        held: Modifiers,
        key: Option<String>,
        rejected: bool,
    },
    /// A complete combination is down and waits for its key-up or the next
    /// modifiers change.
    Holding(Combo),
}

/// What reaches the recorder, in terms free of any event type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Start,
    /// The held modifiers changed.
    Modifiers(Modifiers),
    /// A non-modifier key went down. `key` is `None` for a key no global
    /// shortcut can use.
    KeyDown {
        modifiers: Modifiers,
        key: Option<String>,
    },
    KeyUp,
    /// Escape or the cancel button.
    Cancel,
}

/// What the owner of the recorder does next. The state is `Idle` again
/// after either of the two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    None,
    Commit(Combo),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorder {
    state: State,
}

impl Recorder {
    pub fn new() -> Self {
        Self { state: State::Idle }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn is_recording(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    pub fn handle(&mut self, input: Input) -> Effect {
        match (&mut self.state, input) {
            // Starting while recording clears a rejection and a held key
            // but keeps listening.
            (_, Input::Start) => {
                self.state = State::Recording {
                    held: Modifiers::default(),
                    key: None,
                    rejected: false,
                };
                Effect::None
            }
            (State::Idle, _) => Effect::None,

            (State::Recording { held, .. }, Input::Modifiers(now)) => {
                *held = now;
                Effect::None
            }
            // The key-up of a key pressed with Cmd held may never come, so
            // the next modifiers change ends the combination as well.
            (State::Holding(_), Input::Modifiers(_) | Input::KeyUp) => self.finish_holding(),

            (State::Recording { key, .. }, Input::KeyUp) => {
                *key = None;
                Effect::None
            }

            (_, Input::KeyDown { modifiers, key }) => self.key_down(modifiers, key),

            (_, Input::Cancel) => {
                self.state = State::Idle;
                Effect::Cancelled
            }
        }
    }

    fn finish_holding(&mut self) -> Effect {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Holding(combo) => Effect::Commit(combo),
            other => {
                self.state = other;
                Effect::None
            }
        }
    }

    fn key_down(&mut self, modifiers: Modifiers, key: Option<String>) -> Effect {
        let complete = key
            .clone()
            .map(|key| Combo { modifiers, key })
            .filter(Combo::is_complete);
        if let Some(combo) = complete {
            self.state = State::Holding(combo);
            return Effect::None;
        }
        // An incomplete key leaves a combination already held alone: the
        // person may be mid-chord.
        if let State::Recording {
            held,
            key: shown,
            rejected,
        } = &mut self.state
        {
            *held = modifiers;
            *shown = key;
            *rejected = true;
        }
        Effect::None
    }

    /// The key caps of the live preview. Empty while nothing is held.
    pub fn preview_caps(&self) -> Vec<String> {
        match &self.state {
            State::Idle => Vec::new(),
            State::Recording { held, key, .. } => caps(*held, key.as_deref()),
            State::Holding(combo) => combo.caps(),
        }
    }

    /// Whether a key was rejected during this recording.
    pub fn is_rejected(&self) -> bool {
        matches!(self.state, State::Recording { rejected: true, .. })
    }

    /// The line below the recorder.
    pub fn hint(&self) -> HintKind {
        if self.is_rejected() {
            HintKind::Rejected
        } else {
            HintKind::Idle
        }
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;
    const CTRL: Modifiers = Modifiers::CONTROL;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const CMD: Modifiers = Modifiers::COMMAND;
    const CTRL_ALT: Modifiers = Modifiers {
        control: true,
        alt: true,
        ..NONE
    };
    const CMD_SHIFT: Modifiers = Modifiers {
        command: true,
        shift: true,
        ..NONE
    };

    fn combo(modifiers: Modifiers, key: &str) -> Combo {
        Combo {
            modifiers,
            key: key.to_owned(),
        }
    }

    fn key_down(modifiers: Modifiers, key: &str) -> Input {
        Input::KeyDown {
            modifiers,
            key: Some(key.to_owned()),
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
    fn a_complete_key_down_waits_for_its_release() {
        let mut recorder = recording();
        assert_eq!(recorder.handle(Input::Modifiers(CMD)), Effect::None);
        assert_eq!(recorder.handle(key_down(CMD, "K")), Effect::None);
        assert_eq!(recorder.state(), &State::Holding(combo(CMD, "K")));
        assert_eq!(recorder.preview_caps(), ["⌘", "K"]);
    }

    #[test]
    fn key_up_commits_a_complete_combo() {
        let mut recorder = recording();
        recorder.handle(key_down(CTRL_ALT, "Space"));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(CTRL_ALT, "Space"))
        );
        assert!(!recorder.is_recording());
    }

    #[test]
    fn a_function_key_alone_commits_on_key_up() {
        let mut recorder = recording();
        recorder.handle(key_down(NONE, "F5"));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(NONE, "F5"))
        );
    }

    #[test]
    fn the_next_modifiers_change_commits_when_the_key_up_is_withheld() {
        // macOS may not deliver the key-up of a key pressed with Cmd held;
        // releasing Cmd then commits.
        let mut recorder = recording();
        recorder.handle(Input::Modifiers(CMD_SHIFT));
        recorder.handle(key_down(CMD_SHIFT, "Space"));
        assert_eq!(
            recorder.handle(Input::Modifiers(CMD)),
            Effect::Commit(combo(CMD_SHIFT, "Space"))
        );
        assert!(!recorder.is_recording());
    }

    #[test]
    fn the_first_of_key_up_and_modifiers_change_wins() {
        let mut recorder = recording();
        recorder.handle(key_down(CMD, "K"));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(CMD, "K"))
        );
        // The Cmd release that follows reaches an idle recorder.
        assert_eq!(recorder.handle(Input::Modifiers(NONE)), Effect::None);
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
        recorder.handle(key_down(CMD, "K"));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(CMD, "K"))
        );
    }

    #[test]
    fn a_rejected_key_while_holding_keeps_the_complete_combo() {
        let mut recorder = recording();
        recorder.handle(key_down(CMD, "K"));
        assert_eq!(recorder.handle(key_down(NONE, "B")), Effect::None);
        assert_eq!(recorder.state(), &State::Holding(combo(CMD, "K")));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(CMD, "K"))
        );
    }

    #[test]
    fn a_later_complete_key_replaces_the_one_held() {
        let mut recorder = recording();
        recorder.handle(key_down(CMD, "K"));
        recorder.handle(key_down(CMD, "L"));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(CMD, "L"))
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
    fn cancel_drops_a_held_combo() {
        let mut recorder = recording();
        recorder.handle(key_down(CMD, "K"));
        assert_eq!(recorder.handle(Input::Cancel), Effect::Cancelled);
        assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
    }

    #[test]
    fn nothing_commits_after_the_recording_ended() {
        let mut recorder = recording();
        recorder.handle(Input::Cancel);
        assert_eq!(recorder.handle(key_down(CMD, "K")), Effect::None);
        assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
    }
}
