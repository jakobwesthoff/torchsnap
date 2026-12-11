// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The vocabulary of keys: how a key combination is named, drawn on key
//! caps, said to a screen reader, stored as an accelerator and bound as a
//! GPUI keystroke.
//!
//! A key is a [`PhysicalKey`]. At the edges, where the platform's key
//! capture reports a key and where an accelerator is stored, it is named
//! by its accelerator name: `A`, `5`, `F12`, `Space`, `Enter`, `Escape`,
//! `ArrowUp`, `PageDown`, `Comma`, `Backquote`, `Numpad0`. The cap shows a
//! glyph or a short name, the spoken name comes from the cap, and the GPUI
//! keystroke has its own names because GPUI names punctuation by the
//! character.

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

    /// The held modifiers in menu order, which is also the order of the
    /// accelerator string and of a GPUI keystroke.
    pub fn held(self) -> impl Iterator<Item = Modifier> {
        [
            (self.control, Modifier::Control),
            (self.alt, Modifier::Alt),
            (self.shift, Modifier::Shift),
            (self.command, Modifier::Super),
        ]
        .into_iter()
        .filter_map(|(held, modifier)| held.then_some(modifier))
    }

    /// The modifier glyphs, in the order of [`Modifiers::held`].
    pub fn caps(self) -> impl Iterator<Item = &'static str> {
        self.held().map(Modifier::cap)
    }

    fn tokens(self) -> impl Iterator<Item = &'static str> {
        self.held().map(Modifier::token)
    }

    fn keystroke_names(self) -> impl Iterator<Item = &'static str> {
        self.held().map(Modifier::keystroke_name)
    }
}

/// One modifier key. `Super` is the Cmd key on macOS, as the accelerator
/// syntax names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    Control,
    Alt,
    Shift,
    Super,
}

impl Modifier {
    fn cap(self) -> &'static str {
        match self {
            Modifier::Control => "⌃",
            Modifier::Alt => "⌥",
            Modifier::Shift => "⇧",
            Modifier::Super => "⌘",
        }
    }

    /// The modifier's token in a stored accelerator.
    fn token(self) -> &'static str {
        match self {
            Modifier::Control => "Control",
            Modifier::Alt => "Alt",
            Modifier::Shift => "Shift",
            Modifier::Super => "Super",
        }
    }

    /// The modifier's name in a GPUI keystroke.
    fn keystroke_name(self) -> &'static str {
        match self {
            Modifier::Control => "ctrl",
            Modifier::Alt => "alt",
            Modifier::Shift => "shift",
            Modifier::Super => "cmd",
        }
    }
}

// =========================================================
// Keys
// =========================================================

/// A non-modifier key. The variants are the physical keys, named like W3C
/// `KeyboardEvent.code` without the `Key` and `Digit` prefixes
/// ([`PhysicalKey::name`]), which is also the accelerator vocabulary
/// stored in settings. The variants with a number hold it in the range
/// their names have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhysicalKey {
    /// `A` to `Z`, in upper case.
    Letter(char),
    /// `0` to `9` of the main block.
    Digit(u8),
    /// `F1` to `F24`, the range the accelerator parser accepts.
    Function(u8),
    /// `Numpad0` to `Numpad9`.
    NumpadDigit(u8),
    NumpadDecimal,
    NumpadMultiply,
    NumpadAdd,
    NumpadSubtract,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumLock,
    Space,
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Backquote,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
}

/// The names of the keys that carry a number, indexed by it, so
/// [`PhysicalKey::name`] hands out a `&'static str` for them too.
const LETTER_NAMES: [&str; 26] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z",
];
const DIGIT_NAMES: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
const FUNCTION_NAMES: [&str; 24] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15",
    "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];
const NUMPAD_DIGIT_NAMES: [&str; 10] = [
    "Numpad0", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5", "Numpad6", "Numpad7",
    "Numpad8", "Numpad9",
];

/// Every key without a number, the ones [`PhysicalKey::from_name`] finds by their
/// name.
pub(crate) const NAMED_KEYS: [PhysicalKey; 34] = [
    PhysicalKey::NumpadDecimal,
    PhysicalKey::NumpadMultiply,
    PhysicalKey::NumpadAdd,
    PhysicalKey::NumpadSubtract,
    PhysicalKey::NumpadDivide,
    PhysicalKey::NumpadEnter,
    PhysicalKey::NumpadEqual,
    PhysicalKey::NumLock,
    PhysicalKey::Space,
    PhysicalKey::Enter,
    PhysicalKey::Tab,
    PhysicalKey::Backspace,
    PhysicalKey::Delete,
    PhysicalKey::Escape,
    PhysicalKey::Insert,
    PhysicalKey::Home,
    PhysicalKey::End,
    PhysicalKey::PageUp,
    PhysicalKey::PageDown,
    PhysicalKey::ArrowUp,
    PhysicalKey::ArrowDown,
    PhysicalKey::ArrowLeft,
    PhysicalKey::ArrowRight,
    PhysicalKey::Backquote,
    PhysicalKey::Minus,
    PhysicalKey::Equal,
    PhysicalKey::BracketLeft,
    PhysicalKey::BracketRight,
    PhysicalKey::Backslash,
    PhysicalKey::Semicolon,
    PhysicalKey::Quote,
    PhysicalKey::Comma,
    PhysicalKey::Period,
    PhysicalKey::Slash,
];

impl PhysicalKey {
    /// The key an accelerator name stands for. Only the exact names of the
    /// module docs count; `None` for anything else.
    pub fn from_name(name: &str) -> Option<PhysicalKey> {
        let position = |names: &[&str]| names.iter().position(|known| *known == name);
        if let Some(index) = position(&LETTER_NAMES) {
            return Some(PhysicalKey::Letter(char::from(b'A' + index as u8)));
        }
        if let Some(index) = position(&DIGIT_NAMES) {
            return Some(PhysicalKey::Digit(index as u8));
        }
        if let Some(index) = position(&FUNCTION_NAMES) {
            return Some(PhysicalKey::Function(index as u8 + 1));
        }
        if let Some(index) = position(&NUMPAD_DIGIT_NAMES) {
            return Some(PhysicalKey::NumpadDigit(index as u8));
        }
        NAMED_KEYS.into_iter().find(|key| key.name() == name)
    }

    /// The accelerator name, as the key capture reports it and an
    /// accelerator stores it.
    pub fn name(self) -> &'static str {
        // A number outside its range is a key no name exists for, built
        // by hand in code; that is a bug, not input.
        let numbered = |names: &[&'static str], index: usize| -> &'static str {
            names
                .get(index)
                .copied()
                .expect("a numbered key is built within its range")
        };
        match self {
            PhysicalKey::Letter(letter) => {
                numbered(&LETTER_NAMES, usize::from(letter as u8 - b'A'))
            }
            PhysicalKey::Digit(digit) => numbered(&DIGIT_NAMES, usize::from(digit)),
            PhysicalKey::Function(number) => numbered(&FUNCTION_NAMES, usize::from(number) - 1),
            PhysicalKey::NumpadDigit(digit) => numbered(&NUMPAD_DIGIT_NAMES, usize::from(digit)),
            PhysicalKey::NumpadDecimal => "NumpadDecimal",
            PhysicalKey::NumpadMultiply => "NumpadMultiply",
            PhysicalKey::NumpadAdd => "NumpadAdd",
            PhysicalKey::NumpadSubtract => "NumpadSubtract",
            PhysicalKey::NumpadDivide => "NumpadDivide",
            PhysicalKey::NumpadEnter => "NumpadEnter",
            PhysicalKey::NumpadEqual => "NumpadEqual",
            PhysicalKey::NumLock => "NumLock",
            PhysicalKey::Space => "Space",
            PhysicalKey::Enter => "Enter",
            PhysicalKey::Tab => "Tab",
            PhysicalKey::Backspace => "Backspace",
            PhysicalKey::Delete => "Delete",
            PhysicalKey::Escape => "Escape",
            PhysicalKey::Insert => "Insert",
            PhysicalKey::Home => "Home",
            PhysicalKey::End => "End",
            PhysicalKey::PageUp => "PageUp",
            PhysicalKey::PageDown => "PageDown",
            PhysicalKey::ArrowUp => "ArrowUp",
            PhysicalKey::ArrowDown => "ArrowDown",
            PhysicalKey::ArrowLeft => "ArrowLeft",
            PhysicalKey::ArrowRight => "ArrowRight",
            PhysicalKey::Backquote => "Backquote",
            PhysicalKey::Minus => "Minus",
            PhysicalKey::Equal => "Equal",
            PhysicalKey::BracketLeft => "BracketLeft",
            PhysicalKey::BracketRight => "BracketRight",
            PhysicalKey::Backslash => "Backslash",
            PhysicalKey::Semicolon => "Semicolon",
            PhysicalKey::Quote => "Quote",
            PhysicalKey::Comma => "Comma",
            PhysicalKey::Period => "Period",
            PhysicalKey::Slash => "Slash",
        }
    }

    /// Whether the key is one of F1 to F24, which may become a global
    /// shortcut without a modifier.
    pub fn is_function(self) -> bool {
        matches!(self, PhysicalKey::Function(_))
    }

    /// The name GPUI gives the key in a keystroke: named keys in lower case
    /// and punctuation by its character. `None` for the numeric keypad,
    /// which GPUI has no names for.
    pub fn gpui_name(self) -> Option<String> {
        let named = match self {
            PhysicalKey::ArrowUp => "up",
            PhysicalKey::ArrowDown => "down",
            PhysicalKey::ArrowLeft => "left",
            PhysicalKey::ArrowRight => "right",
            PhysicalKey::Comma => ",",
            PhysicalKey::Minus => "-",
            PhysicalKey::Equal => "=",
            PhysicalKey::Period => ".",
            PhysicalKey::Slash => "/",
            PhysicalKey::Semicolon => ";",
            PhysicalKey::Quote => "'",
            PhysicalKey::Backquote => "`",
            PhysicalKey::BracketLeft => "[",
            PhysicalKey::BracketRight => "]",
            PhysicalKey::Backslash => "\\",
            PhysicalKey::NumpadDigit(_)
            | PhysicalKey::NumpadDecimal
            | PhysicalKey::NumpadMultiply
            | PhysicalKey::NumpadAdd
            | PhysicalKey::NumpadSubtract
            | PhysicalKey::NumpadDivide
            | PhysicalKey::NumpadEnter
            | PhysicalKey::NumpadEqual => return None,
            other => return Some(other.name().to_ascii_lowercase()),
        };
        Some(named.to_owned())
    }
}

impl std::fmt::Display for PhysicalKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

// =========================================================
// Combinations
// =========================================================

/// A non-modifier key with the modifiers held while it went down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Modifiers,
    pub key: PhysicalKey,
}

impl Combo {
    pub fn new(modifiers: Modifiers, key: PhysicalKey) -> Self {
        Self { modifiers, key }
    }

    /// A key without modifiers.
    pub fn key(key: PhysicalKey) -> Self {
        Self::new(Modifiers::NONE, key)
    }

    /// Whether the combination may become a global shortcut.
    pub fn is_complete(&self) -> bool {
        self.modifiers.guards_typing() || self.key.is_function()
    }

    /// The stored form: modifiers in the order Control, Alt, Shift, Super,
    /// then the key's name, joined by `+`.
    pub fn accelerator(&self) -> String {
        let mut parts: Vec<&str> = self.modifiers.tokens().collect();
        parts.push(self.key.name());
        parts.join("+")
    }

    /// The key caps the combination is shown as.
    pub fn caps(&self) -> Vec<String> {
        caps(self.modifiers, Some(self.key))
    }

    /// The combination in words for a screen reader, which does not read
    /// the glyphs of the caps: `Command Shift R`, `Return`.
    pub fn spoken(&self) -> String {
        spoken_combo(&self.caps(), "")
    }

    /// The combination as a GPUI keystroke for a key binding
    /// (`shift-cmd-r`). `None` for a key GPUI has no name for.
    pub fn keystroke(&self) -> Option<String> {
        let key = self.key.gpui_name()?;
        let mut parts: Vec<String> = self
            .modifiers
            .keystroke_names()
            .map(str::to_owned)
            .collect();
        parts.push(key);
        Some(parts.join("-"))
    }
}

/// The caps of some held modifiers and an optional key.
pub fn caps(modifiers: Modifiers, key: Option<PhysicalKey>) -> Vec<String> {
    modifiers
        .caps()
        .map(str::to_owned)
        .chain(key.map(key_cap))
        .collect()
}

/// How a key reads on a key cap: a glyph, the character of a punctuation
/// key, or its name.
pub fn key_cap(key: PhysicalKey) -> String {
    match key {
        PhysicalKey::ArrowUp => "↑",
        PhysicalKey::ArrowDown => "↓",
        PhysicalKey::ArrowLeft => "←",
        PhysicalKey::ArrowRight => "→",
        PhysicalKey::Enter => "↵",
        PhysicalKey::Escape => "Esc",
        PhysicalKey::Tab => "⇥",
        PhysicalKey::Backspace => "⌫",
        PhysicalKey::Delete => "⌦",
        PhysicalKey::PageUp => "PgUp",
        PhysicalKey::PageDown => "PgDn",
        PhysicalKey::Comma => ",",
        PhysicalKey::Minus => "-",
        PhysicalKey::Equal => "=",
        PhysicalKey::Period => ".",
        PhysicalKey::Slash => "/",
        PhysicalKey::Semicolon => ";",
        PhysicalKey::Quote => "'",
        PhysicalKey::Backquote => "`",
        PhysicalKey::BracketLeft => "[",
        PhysicalKey::BracketRight => "]",
        PhysicalKey::Backslash => "\\",
        other => other.name(),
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
            _ => keys.push(match PhysicalKey::from_name(token) {
                Some(key) => key_cap(key),
                // A hand-edited settings file can hold a token no key is
                // named by, such as `k`; it shows as written, a single
                // character in upper case.
                None if token.len() == 1 => token.to_uppercase(),
                None => token.to_owned(),
            }),
        }
    }
    modifiers.caps().map(str::to_owned).chain(keys).collect()
}

// =========================================================
// GPUI's view of the host
// =========================================================

/// The operating system whose key spelling GPUI's `unparse` and `display`
/// take. The shipped app runs on macOS, development also on Linux. GPUI reads
/// the same answer from its platform, which `KeyBinding::load` uses; a
/// test compares the two.
pub fn host_os() -> gpui::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else {
        gpui::OperatingSystem::Linux
    }
}

/// A keystroke written at run time, parsed for the host. `Keystroke::parse`
/// takes only a `&'static str`.
pub fn parse_keystroke(source: &str) -> Result<gpui::Keystroke, gpui::InvalidKeystrokeError> {
    gpui::Keystroke::parse_with_os(source, host_os())
}

/// A key binding for a keystroke written at run time, such as the one a
/// `Combo` makes. `KeyBinding::new` takes only a `&'static str`, so a
/// keystroke built with `format!` goes through `KeyBinding::load`, which
/// parses it against the platform `cx` belongs to.
///
/// Panics on a keystroke or a context GPUI cannot parse, as `KeyBinding::new`
/// does: every caller builds them from tables the tests walk.
pub fn runtime_binding(
    keystroke: &str,
    action: impl gpui::Action,
    context: Option<&str>,
    cx: &gpui::App,
) -> gpui::KeyBinding {
    let context = context.map(|source| {
        std::rc::Rc::new(
            gpui::KeyBindingContextPredicate::parse(source)
                .expect("the key context of a binding parses"),
        )
    });
    gpui::KeyBinding::load(keystroke, Box::new(action), context, false, None, cx)
        .expect("the keystroke of a binding parses")
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
