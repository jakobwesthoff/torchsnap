// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The vocabulary of keys: how a key combination is named, drawn on key
//! caps, said to a screen reader, stored as an accelerator and bound as a
//! GPUI keystroke.
//!
//! A key is named by the accelerator (W3C code) name the platform's key
//! capture produces: `A`, `5`, `F12`, `Space`, `Enter`, `Escape`,
//! `ArrowUp`, `PageDown`, `Comma`, `Backquote`, `Numpad0`. Everything else
//! derives from that name: the cap shows a glyph or a short name, the
//! spoken name comes from the cap, and the GPUI keystroke has its own
//! table because GPUI names punctuation by the character.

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
    pub const NONE: Self = Self {
        control: false,
        alt: false,
        shift: false,
        command: false,
    };
    pub const CONTROL: Self = Self {
        control: true,
        ..Self::NONE
    };
    pub const ALT: Self = Self {
        alt: true,
        ..Self::NONE
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ..Self::NONE
    };
    pub const COMMAND: Self = Self {
        command: true,
        ..Self::NONE
    };

    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Whether one of the three modifiers that make a combination safe to
    /// register is held. Shift alone is not one.
    pub(crate) fn guards_typing(self) -> bool {
        self.control || self.alt || self.command
    }

    /// The modifier glyphs in menu order, which is also the order of the
    /// accelerator string.
    pub fn caps(self) -> impl Iterator<Item = &'static str> {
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

    /// The modifier names of a GPUI keystroke, in the order GPUI prints
    /// them.
    fn keystroke_names(self) -> impl Iterator<Item = &'static str> {
        [
            (self.control, "ctrl"),
            (self.alt, "alt"),
            (self.shift, "shift"),
            (self.command, "cmd"),
        ]
        .into_iter()
        .filter_map(|(held, name)| held.then_some(name))
    }
}

/// A non-modifier key with the modifiers held while it went down. `key` is
/// the accelerator name of the physical key (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Modifiers,
    pub key: String,
}

impl Combo {
    pub fn new(modifiers: Modifiers, key: impl Into<String>) -> Self {
        Self {
            modifiers,
            key: key.into(),
        }
    }

    /// A key without modifiers.
    pub fn key(key: impl Into<String>) -> Self {
        Self::new(Modifiers::NONE, key)
    }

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

    /// The combination in words for a screen reader, which does not read
    /// the glyphs of the caps: `Command Shift R`, `Return`.
    pub fn spoken(&self) -> String {
        spoken_combo(&self.caps(), "")
    }

    /// The combination as a GPUI keystroke for a key binding
    /// (`shift-cmd-r`). `None` for a key GPUI has no name for.
    pub fn keystroke(&self) -> Option<String> {
        let key = gpui_key(&self.key)?;
        let mut parts: Vec<String> = self
            .modifiers
            .keystroke_names()
            .map(str::to_owned)
            .collect();
        parts.push(key);
        Some(parts.join("-"))
    }
}

/// F1 through F24, the range the accelerator parser accepts.
pub fn is_function_key(name: &str) -> bool {
    name.strip_prefix('F')
        .filter(|digits| !digits.starts_with('0'))
        .and_then(|digits| digits.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

/// The caps of some held modifiers and an optional key name.
pub fn caps(modifiers: Modifiers, key: Option<&str>) -> Vec<String> {
    modifiers
        .caps()
        .map(str::to_owned)
        .chain(key.map(key_cap))
        .collect()
}

/// How a key name reads on a key cap: a glyph, the character of a
/// punctuation key, or a short name.
pub fn key_cap(name: &str) -> String {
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
        "Comma" => ",",
        "Minus" => "-",
        "Equal" => "=",
        "Period" => ".",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "Backquote" => "`",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        other if other.len() == 1 => return other.to_uppercase(),
        other => return other.to_owned(),
    }
    .to_owned()
}

/// How a cap is said: the glyphs of the modifiers and arrows and the
/// punctuation characters have names a reader would otherwise skip or
/// mangle.
pub fn spoken_cap(cap: &str) -> &str {
    match cap {
        "⌃" => "Control",
        "⌥" => "Option",
        "⇧" => "Shift",
        "⌘" => "Command",
        "↑" => "Up Arrow",
        "↓" => "Down Arrow",
        "←" => "Left Arrow",
        "→" => "Right Arrow",
        "↵" => "Return",
        "⇥" => "Tab",
        "⌫" => "Delete",
        "⌦" => "Forward Delete",
        "Esc" => "Escape",
        "PgUp" => "Page Up",
        "PgDn" => "Page Down",
        "," => "Comma",
        "-" => "Minus",
        "=" => "Equal",
        "." => "Period",
        "/" => "Slash",
        ";" => "Semicolon",
        "'" => "Quote",
        "`" => "Backquote",
        "[" => "Left Bracket",
        "]" => "Right Bracket",
        "\\" => "Backslash",
        other => other,
    }
}

/// The caps as words, `not_set` for none.
pub fn spoken_combo<S: AsRef<str>>(caps: &[S], not_set: &str) -> String {
    if caps.is_empty() {
        return not_set.to_owned();
    }
    caps.iter()
        .map(|cap| spoken_cap(cap.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The name GPUI gives a key in a keystroke: named keys in lower case and
/// punctuation by its character. `None` for a key GPUI has no name for
/// (the numeric keypad).
pub fn gpui_key(name: &str) -> Option<String> {
    let named = match name {
        "ArrowUp" => "up",
        "ArrowDown" => "down",
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "Comma" => ",",
        "Minus" => "-",
        "Equal" => "=",
        "Period" => ".",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "Backquote" => "`",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        other if other.starts_with("Numpad") => return None,
        other => return Some(other.to_ascii_lowercase()),
    };
    Some(named.to_owned())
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
            _ => keys.push(key_cap(token)),
        }
    }
    modifiers.caps().map(str::to_owned).chain(keys).collect()
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use global_hotkey::hotkey::{Code, HotKey, Modifiers as HotKeyModifiers};

    use super::*;

    const CMD_SHIFT: Modifiers = Modifiers {
        command: true,
        shift: true,
        ..Modifiers::NONE
    };

    /// The names the platform's key capture produces (`accelerator_name`).
    pub(crate) const KEY_NAMES: &[&str] = &[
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

    // ----- the accelerator string -----

    #[test]
    fn accelerators_keep_the_order_control_alt_shift_super_key() {
        let all = Modifiers {
            control: true,
            alt: true,
            shift: true,
            command: true,
        };
        let control_alt = Modifiers {
            control: true,
            alt: true,
            ..Modifiers::NONE
        };
        let cases = [
            (Combo::new(control_alt, "Space"), "Control+Alt+Space"),
            (Combo::new(CMD_SHIFT, "V"), "Shift+Super+V"),
            (Combo::new(Modifiers::COMMAND, "5"), "Super+5"),
            (Combo::key("F5"), "F5"),
            (Combo::new(Modifiers::ALT, "ArrowUp"), "Alt+ArrowUp"),
            (
                Combo::new(all, "Backquote"),
                "Control+Alt+Shift+Super+Backquote",
            ),
            (Combo::new(Modifiers::SHIFT, "F12"), "Shift+F12"),
        ];
        for (combo, expected) in cases {
            assert_eq!(combo.accelerator(), expected);
        }
    }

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
            let accelerator = Combo::new(modifiers, *name).accelerator();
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
            (Modifiers::CONTROL, HotKeyModifiers::CONTROL),
            (Modifiers::ALT, HotKeyModifiers::ALT),
            (Modifiers::SHIFT, HotKeyModifiers::SHIFT),
            (Modifiers::COMMAND, HotKeyModifiers::SUPER),
        ];
        for (modifiers, expected) in cases {
            let hotkey = HotKey::from_str(&Combo::new(modifiers, "K").accelerator())
                .expect("a modifier and a letter parse");
            assert_eq!(hotkey.mods, expected);
        }
    }

    // ----- what counts as complete -----

    #[test]
    fn ctrl_alt_or_cmd_with_a_key_is_complete() {
        let control_alt = Modifiers {
            control: true,
            alt: true,
            ..Modifiers::NONE
        };
        for modifiers in [
            Modifiers::CONTROL,
            Modifiers::ALT,
            Modifiers::COMMAND,
            CMD_SHIFT,
            control_alt,
        ] {
            assert!(Combo::new(modifiers, "K").is_complete(), "{modifiers:?}");
        }
    }

    #[test]
    fn function_keys_are_complete_alone() {
        for key in ["F1", "F5", "F12", "F24"] {
            assert!(Combo::key(key).is_complete(), "{key}");
        }
    }

    #[test]
    fn shift_alone_or_nothing_is_not_enough() {
        assert!(!Combo::new(Modifiers::SHIFT, "A").is_complete());
        assert!(!Combo::key("A").is_complete());
        assert!(!Combo::key("Space").is_complete());
        assert!(!Combo::new(Modifiers::SHIFT, "Enter").is_complete());
    }

    #[test]
    fn only_f1_to_f24_are_function_keys() {
        for key in ["F0", "F25", "F", "F01", "FA", "Fn", "Home"] {
            assert!(!is_function_key(key), "{key}");
        }
    }

    // ----- caps -----

    #[test]
    fn a_combo_shows_modifier_glyphs_then_the_key() {
        let control_alt = Modifiers {
            control: true,
            alt: true,
            ..Modifiers::NONE
        };
        assert_eq!(Combo::new(CMD_SHIFT, "V").caps(), ["⇧", "⌘", "V"]);
        assert_eq!(Combo::new(control_alt, "Space").caps(), ["⌃", "⌥", "Space"]);
        assert_eq!(Combo::key("F5").caps(), ["F5"]);
        assert_eq!(Combo::new(Modifiers::COMMAND, "ArrowUp").caps(), ["⌘", "↑"]);
        assert_eq!(Combo::new(Modifiers::COMMAND, "Enter").caps(), ["⌘", "↵"]);
        assert_eq!(
            Combo::new(Modifiers::COMMAND, "Backspace").caps(),
            ["⌘", "⌫"]
        );
    }

    #[test]
    fn the_page_keys_read_as_pgup_and_pgdn() {
        assert_eq!(Combo::key("PageUp").caps(), ["PgUp"]);
        assert_eq!(
            Combo::new(Modifiers::COMMAND, "PageDown").caps(),
            ["⌘", "PgDn"]
        );
        assert_eq!(caps_of_accelerator("PageDown"), ["PgDn"]);
    }

    #[test]
    fn a_punctuation_key_is_shown_as_its_character() {
        let cases = [
            ("Comma", ","),
            ("Minus", "-"),
            ("Equal", "="),
            ("Period", "."),
            ("Slash", "/"),
            ("Semicolon", ";"),
            ("Quote", "'"),
            ("Backquote", "`"),
            ("BracketLeft", "["),
            ("BracketRight", "]"),
            ("Backslash", "\\"),
        ];
        for (name, cap) in cases {
            assert_eq!(key_cap(name), cap, "{name}");
        }
        assert_eq!(Combo::new(Modifiers::COMMAND, "Comma").caps(), ["⌘", ","]);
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

    // ----- spoken -----

    #[test]
    fn glyphs_are_said_by_the_name_of_the_key() {
        assert_eq!(spoken_cap("⌘"), "Command");
        assert_eq!(spoken_cap("K"), "K");
        assert_eq!(spoken_combo(&["⌘", "⇧", "R"], "not set"), "Command Shift R");
        assert_eq!(spoken_combo::<&str>(&[], "not set"), "not set");
    }

    #[test]
    fn the_short_names_and_punctuation_are_said_in_full() {
        let cases = [
            ("Esc", "Escape"),
            ("PgUp", "Page Up"),
            ("PgDn", "Page Down"),
            (",", "Comma"),
            ("⌦", "Forward Delete"),
            ("[", "Left Bracket"),
            ("Space", "Space"),
            ("F5", "F5"),
        ];
        for (cap, spoken) in cases {
            assert_eq!(spoken_cap(cap), spoken, "{cap}");
        }
    }

    #[test]
    fn a_combo_is_spoken_modifiers_in_menu_order_then_the_key() {
        let spoken = |modifiers, key| Combo::new(modifiers, key).spoken();
        assert_eq!(spoken(Modifiers::NONE, "Enter"), "Return");
        assert_eq!(spoken(Modifiers::COMMAND, "Enter"), "Command Return");
        assert_eq!(spoken(CMD_SHIFT, "R"), "Shift Command R");
        assert_eq!(spoken(Modifiers::COMMAND, "Backspace"), "Command Delete");
        assert_eq!(spoken(Modifiers::COMMAND, "Comma"), "Command Comma");
        assert_eq!(spoken(Modifiers::NONE, "ArrowUp"), "Up Arrow");
        assert_eq!(spoken(Modifiers::NONE, "PageUp"), "Page Up");
        assert_eq!(spoken(Modifiers::NONE, "Escape"), "Escape");
    }

    // ----- GPUI keystrokes -----

    #[test]
    fn keystrokes_name_modifiers_in_gpui_order() {
        let keystroke = |modifiers, key| Combo::new(modifiers, key).keystroke();
        assert_eq!(
            keystroke(Modifiers::NONE, "Enter").as_deref(),
            Some("enter")
        );
        assert_eq!(
            keystroke(Modifiers::COMMAND, "Enter").as_deref(),
            Some("cmd-enter")
        );
        assert_eq!(keystroke(CMD_SHIFT, "R").as_deref(), Some("shift-cmd-r"));
        assert_eq!(
            keystroke(Modifiers::COMMAND, "Comma").as_deref(),
            Some("cmd-,")
        );
        assert_eq!(keystroke(Modifiers::NONE, "ArrowUp").as_deref(), Some("up"));
        assert_eq!(
            keystroke(Modifiers::NONE, "PageUp").as_deref(),
            Some("pageup")
        );
        assert_eq!(keystroke(Modifiers::NONE, "Numpad0"), None);
    }

    #[test]
    fn every_captured_key_has_a_cap_a_spoken_name_and_a_keystroke_gpui_parses() {
        for name in KEY_NAMES {
            let combo = Combo::new(Modifiers::COMMAND, *name);
            assert!(!combo.caps().is_empty(), "{name}");
            assert!(!combo.spoken().is_empty(), "{name}");
            match combo.keystroke() {
                Some(keystroke) => {
                    let parsed = gpui::Keystroke::parse(&keystroke)
                        .unwrap_or_else(|error| panic!("{keystroke} does not parse: {error}"));
                    assert!(parsed.modifiers.platform, "{keystroke}");
                    assert_eq!(
                        Some(parsed.key),
                        gpui_key(name),
                        "{keystroke} keeps the key apart from its modifiers"
                    );
                }
                None => assert!(name.starts_with("Numpad"), "{name} has no keystroke"),
            }
        }
    }
}
