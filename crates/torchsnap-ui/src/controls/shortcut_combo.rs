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

/// The modifier keys held at some moment. `command` is the Cmd key, which
/// the accelerator syntax calls `Super`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub command: bool,
}

impl Modifiers {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Whether one of the three modifiers that make a combination safe to
    /// register is held. Shift alone is not one.
    fn guards_typing(self) -> bool {
        self.control || self.alt || self.command
    }

    /// The modifier glyphs in menu order, which is also the order of the
    /// accelerator string.
    fn caps(self) -> impl Iterator<Item = &'static str> {
        [
            (self.control, "⌃"),
            (self.alt, "⌥"),
            (self.shift, "⇧"),
            (self.command, "⌘"),
        ]
        .into_iter()
        .filter_map(|(held, glyph)| held.then_some(glyph))
    }

    fn tokens(self) -> impl Iterator<Item = &'static str> {
        [
            (self.control, "Control"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.command, "Super"),
        ]
        .into_iter()
        .filter_map(|(held, token)| held.then_some(token))
    }
}

/// A non-modifier key with the modifiers held while it went down. `key` is
/// the accelerator name of the physical key (`A`, `Space`, `F5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Modifiers,
    pub key: String,
}

impl Combo {
    /// Whether the combination may become a global shortcut.
    pub fn is_complete(&self) -> bool {
        self.modifiers.guards_typing() || is_function_key(&self.key)
    }

    /// The stored form: modifiers in the order Control, Alt, Shift, Super,
    /// then the key, joined by `+`.
    pub fn accelerator(&self) -> String {
        let mut parts: Vec<&str> = self.modifiers.tokens().collect();
        parts.push(&self.key);
        parts.join("+")
    }

    /// The key caps the combination is shown as.
    pub fn caps(&self) -> Vec<String> {
        caps(self.modifiers, Some(&self.key))
    }
}

/// F1 through F24, the range the accelerator parser accepts.
pub fn is_function_key(name: &str) -> bool {
    name.strip_prefix('F')
        .filter(|digits| !digits.starts_with('0'))
        .and_then(|digits| digits.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

fn caps(modifiers: Modifiers, key: Option<&str>) -> Vec<String> {
    modifiers
        .caps()
        .map(str::to_owned)
        .chain(key.map(key_label))
        .collect()
}

/// How a key name reads on a key cap.
fn key_label(name: &str) -> String {
    match name {
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "Enter" => "↵",
        "Escape" => "Esc",
        "Tab" => "⇥",
        "Backspace" => "⌫",
        "Delete" => "⌦",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        other if other.len() == 1 => return other.to_uppercase(),
        other => return other.to_owned(),
    }
    .to_owned()
}

/// The key caps of a stored accelerator such as `Super+Shift+V`. Cmd and
/// Control spellings other than ours (`CmdOrCtrl`) resolve to Cmd, the
/// way the parser resolves them on macOS.
pub fn caps_of_accelerator(accelerator: &str) -> Vec<String> {
    // A shortcut that was never set is stored as nothing; it has no caps
    // rather than one blank cap.
    if accelerator.trim().is_empty() {
        return Vec::new();
    }
    let mut modifiers = Modifiers::default();
    let mut keys = Vec::new();
    for token in accelerator.split('+') {
        match token.to_ascii_uppercase().as_str() {
            "CONTROL" | "CTRL" => modifiers.control = true,
            "ALT" | "OPTION" => modifiers.alt = true,
            "SHIFT" => modifiers.shift = true,
            "SUPER" | "COMMAND" | "CMD" | "COMMANDORCONTROL" | "COMMANDORCTRL" | "CMDORCTRL"
            | "CMDORCONTROL" => modifiers.command = true,
            _ => keys.push(key_label(token)),
        }
    }
    modifiers.caps().map(str::to_owned).chain(keys).collect()
}

/// "⌃, ⌥ or ⌘": the modifiers of which a combination needs one.
const HINT_IDLE: &str = "Hold ⌃, ⌥ or ⌘ and press a key. F-keys work on their own. Esc cancels.";
const HINT_REJECTED: &str =
    "Add ⌃, ⌥ or ⌘. Without one, the key would stop working in every other app.";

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
    pub fn hint(&self) -> &'static str {
        if self.is_rejected() {
            HINT_REJECTED
        } else {
            HINT_IDLE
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
    use std::str::FromStr;

    use global_hotkey::hotkey::{Code, HotKey, Modifiers as HotKeyModifiers};

    use super::*;

    const NONE: Modifiers = Modifiers {
        control: false,
        alt: false,
        shift: false,
        command: false,
    };
    const CTRL: Modifiers = Modifiers {
        control: true,
        ..NONE
    };
    const ALT: Modifiers = Modifiers { alt: true, ..NONE };
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..NONE
    };
    const CMD: Modifiers = Modifiers {
        command: true,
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

    // ----- the accelerator string -----

    #[test]
    fn accelerators_keep_the_order_control_alt_shift_super_key() {
        let all = Modifiers {
            control: true,
            alt: true,
            shift: true,
            command: true,
        };
        let cases = [
            (combo(CTRL.with_alt(), "Space"), "Control+Alt+Space"),
            (combo(CMD_SHIFT, "V"), "Shift+Super+V"),
            (combo(CMD, "5"), "Super+5"),
            (combo(NONE, "F5"), "F5"),
            (combo(ALT, "ArrowUp"), "Alt+ArrowUp"),
            (combo(all, "Backquote"), "Control+Alt+Shift+Super+Backquote"),
            (combo(SHIFT, "F12"), "Shift+F12"),
        ];
        for (combo, expected) in cases {
            assert_eq!(combo.accelerator(), expected);
        }
    }

    impl Modifiers {
        fn with_alt(self) -> Self {
            Self { alt: true, ..self }
        }
    }

    /// The names the platform's key capture produces (`accelerator_name`).
    const KEY_NAMES: &[&str] = &[
        "A",
        "M",
        "Z",
        "0",
        "5",
        "9",
        "Backquote",
        "Minus",
        "Equal",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "Semicolon",
        "Quote",
        "Comma",
        "Period",
        "Slash",
        "Space",
        "Enter",
        "Tab",
        "Backspace",
        "Delete",
        "Escape",
        "Insert",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "ArrowLeft",
        "ArrowRight",
        "ArrowDown",
        "ArrowUp",
        "F1",
        "F5",
        "F12",
        "F20",
        "Numpad0",
        "Numpad9",
    ];

    fn parse_code(name: &str) -> Code {
        let code = match name.len() {
            1 if name.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{name}"),
            1 => format!("Digit{name}"),
            _ => name.to_owned(),
        };
        Code::from_str(&code).unwrap_or_else(|_| panic!("{code} is not a key code"))
    }

    #[test]
    fn every_captured_key_name_round_trips_through_hotkey_from_str() {
        let modifiers = Modifiers {
            control: true,
            alt: true,
            shift: true,
            command: true,
        };
        for name in KEY_NAMES {
            let accelerator = combo(modifiers, name).accelerator();
            let hotkey = HotKey::from_str(&accelerator)
                .unwrap_or_else(|error| panic!("{accelerator} does not parse: {error}"));
            assert_eq!(hotkey.key, parse_code(name), "{accelerator}");
            assert_eq!(
                hotkey.mods,
                HotKeyModifiers::CONTROL
                    | HotKeyModifiers::ALT
                    | HotKeyModifiers::SHIFT
                    | HotKeyModifiers::SUPER,
                "{accelerator}"
            );
        }
    }

    #[test]
    fn each_modifier_round_trips_alone() {
        let cases = [
            (CTRL, HotKeyModifiers::CONTROL),
            (ALT, HotKeyModifiers::ALT),
            (SHIFT, HotKeyModifiers::SHIFT),
            (CMD, HotKeyModifiers::SUPER),
        ];
        for (modifiers, expected) in cases {
            let hotkey = HotKey::from_str(&combo(modifiers, "K").accelerator())
                .expect("a modifier and a letter parse");
            assert_eq!(hotkey.mods, expected);
        }
    }

    // ----- what counts as complete -----

    #[test]
    fn ctrl_alt_or_cmd_with_a_key_is_complete() {
        for modifiers in [CTRL, ALT, CMD, CMD_SHIFT, CTRL.with_alt()] {
            assert!(combo(modifiers, "K").is_complete(), "{modifiers:?}");
        }
    }

    #[test]
    fn function_keys_are_complete_alone() {
        for key in ["F1", "F5", "F12", "F24"] {
            assert!(combo(NONE, key).is_complete(), "{key}");
        }
    }

    #[test]
    fn shift_alone_or_nothing_is_not_enough() {
        assert!(!combo(SHIFT, "A").is_complete());
        assert!(!combo(NONE, "A").is_complete());
        assert!(!combo(NONE, "Space").is_complete());
        assert!(!combo(SHIFT, "Enter").is_complete());
    }

    #[test]
    fn only_f1_to_f24_are_function_keys() {
        for key in ["F0", "F25", "F", "F01", "FA", "Fn", "Home"] {
            assert!(!is_function_key(key), "{key}");
        }
    }

    // ----- display -----

    #[test]
    fn a_combo_shows_modifier_glyphs_then_the_key() {
        assert_eq!(combo(CMD_SHIFT, "V").caps(), ["⇧", "⌘", "V"]);
        assert_eq!(combo(CTRL.with_alt(), "Space").caps(), ["⌃", "⌥", "Space"]);
        assert_eq!(combo(NONE, "F5").caps(), ["F5"]);
        assert_eq!(combo(CMD, "ArrowUp").caps(), ["⌘", "↑"]);
        assert_eq!(combo(CMD, "Enter").caps(), ["⌘", "↵"]);
        assert_eq!(combo(CMD, "Backspace").caps(), ["⌘", "⌫"]);
    }

    #[test]
    fn the_page_keys_read_as_pgup_and_pgdn_like_the_key_hints() {
        assert_eq!(combo(NONE, "PageUp").caps(), ["PgUp"]);
        assert_eq!(combo(CMD, "PageDown").caps(), ["⌘", "PgDn"]);
        assert_eq!(caps_of_accelerator("PageDown"), ["PgDn"]);
    }

    #[test]
    fn a_stored_accelerator_shows_the_same_caps() {
        assert_eq!(
            caps_of_accelerator("Control+Alt+Space"),
            ["⌃", "⌥", "Space"]
        );
        assert_eq!(caps_of_accelerator("Shift+Super+V"), ["⇧", "⌘", "V"]);
        assert_eq!(caps_of_accelerator("F5"), ["F5"]);
    }

    #[test]
    fn an_empty_or_blank_accelerator_has_no_caps() {
        assert!(caps_of_accelerator("").is_empty());
        assert!(caps_of_accelerator("  ").is_empty());
    }

    #[test]
    fn other_modifier_spellings_in_a_stored_accelerator_resolve_like_the_parser() {
        assert_eq!(caps_of_accelerator("CmdOrCtrl+Shift+V"), ["⇧", "⌘", "V"]);
        assert_eq!(caps_of_accelerator("ctrl+option+k"), ["⌃", "⌥", "K"]);
        assert_eq!(caps_of_accelerator("Command+Escape"), ["⌘", "Esc"]);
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
        assert_eq!(recorder.hint(), HINT_IDLE);
    }

    #[test]
    fn starting_again_resets_a_rejection() {
        let mut recorder = recording();
        recorder.handle(key_down(NONE, "A"));
        recorder.handle(Input::Start);
        assert_eq!(recorder.hint(), HINT_IDLE);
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
        assert_eq!(recorder.hint(), HINT_IDLE);
    }

    #[test]
    fn a_system_combo_that_never_arrives_leaves_the_recorder_listening() {
        // Cmd+Space is taken by the system: only the modifiers come through.
        let mut recorder = recording();
        recorder.handle(Input::Modifiers(CMD));
        assert_eq!(recorder.handle(Input::Modifiers(NONE)), Effect::None);
        assert_eq!(recorder.hint(), HINT_IDLE);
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
        recorder.handle(key_down(CTRL.with_alt(), "Space"));
        assert_eq!(
            recorder.handle(Input::KeyUp),
            Effect::Commit(combo(CTRL.with_alt(), "Space"))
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
        assert_eq!(recorder.hint(), HINT_REJECTED);
        assert_eq!(recorder.preview_caps(), ["⇧", "A"]);
        assert_eq!(recorder.handle(Input::KeyUp), Effect::None);
        assert!(recorder.is_recording());
        assert_eq!(recorder.hint(), HINT_REJECTED);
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
        assert_eq!(recorder.hint(), HINT_REJECTED);
    }

    #[test]
    fn a_key_no_shortcut_can_use_is_rejected_even_with_cmd() {
        let mut recorder = recording();
        let input = Input::KeyDown {
            modifiers: CMD,
            key: None,
        };
        assert_eq!(recorder.handle(input), Effect::None);
        assert_eq!(recorder.hint(), HINT_REJECTED);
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
