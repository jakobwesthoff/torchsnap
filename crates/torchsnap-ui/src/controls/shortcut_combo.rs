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

use gpui::OperatingSystem;

use crate::keys::{Combo, Modifiers, PhysicalKey, caps, spoken};

/// The system whose labels the recorder shows and says a combination in,
/// on every host.
// TODO: the labels of the system the keys are bound for (`key_system`),
// with `caps_of_accelerator` and `spoken_of_accelerator` following it.
pub(crate) const LABELS: OperatingSystem = OperatingSystem::Mac;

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
        key: Option<PhysicalKey>,
        rejected: bool,
    },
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
        key: Option<PhysicalKey>,
    },
    KeyUp,
    /// Escape or the cancel button.
    Cancel,
}

/// What the owner of the recorder does next. The state is `Idle` again
/// after either of the two. A combination commits at the press of its
/// non-modifier key, as the shortcut fields of System Settings do.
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

    fn key_down(&mut self, modifiers: Modifiers, key: Option<PhysicalKey>) -> Effect {
        let complete = key
            .map(|key| Combo { modifiers, key })
            .filter(Combo::is_complete);
        if let Some(combo) = complete {
            self.state = State::Idle;
            return Effect::Commit(combo);
        }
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
            State::Recording { held, key, .. } => caps(*held, *key, LABELS),
        }
    }

    /// The live preview in words. Empty while nothing is held.
    pub fn preview_spoken(&self) -> String {
        match &self.state {
            State::Idle => String::new(),
            State::Recording { held, key, .. } => spoken(*held, *key, LABELS),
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
#[path = "shortcut_combo_tests.rs"]
mod tests;
