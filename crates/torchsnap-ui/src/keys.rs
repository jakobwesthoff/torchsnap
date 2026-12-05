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
#[path = "keys_tests.rs"]
mod tests;
