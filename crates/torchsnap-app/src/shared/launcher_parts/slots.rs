// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Action slots as the user sees them: the key of each slot, its label,
//! and the footer built from an entry's filled slots. Ported from
//! `src/launcher/actionSlots.ts` and `src/keybindings/platform.ts`
//! (macOS glyphs only).

use crate::ports::launcher::{Action, ActionSlot};

/// A modifier of a slot key, in the order macOS menus show them (⇧⌘;
/// no slot uses ⌃ or ⌥).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Modifier {
    Shift,
    Command,
}

impl Modifier {
    fn glyph(self) -> &'static str {
        match self {
            Modifier::Shift => "⇧",
            Modifier::Command => "⌘",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Modifier::Shift => "Shift",
            Modifier::Command => "Command",
        }
    }

    /// The modifier's name in a GPUI keystroke.
    fn keystroke_name(self) -> &'static str {
        match self {
            Modifier::Shift => "shift",
            Modifier::Command => "cmd",
        }
    }
}

/// A key combination as the footer draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCombo {
    pub modifiers: Vec<Modifier>,
    /// Key name as the React launcher spells it (`Enter`, `Backspace`, `c`).
    pub key: &'static str,
}

impl KeyCombo {
    /// One key cap per modifier, in menu order, then one for the key.
    pub fn caps(&self) -> Vec<&'static str> {
        let mut modifiers = self.modifiers.clone();
        modifiers.sort();
        modifiers.dedup();
        let mut caps: Vec<&'static str> = modifiers.into_iter().map(Modifier::glyph).collect();
        caps.push(key_glyph(self.key));
        caps
    }

    /// The combination in words for a screen reader, since the glyphs are
    /// drawn text it does not read: `Command Shift R`, `Return`.
    pub fn spoken(&self) -> String {
        let mut modifiers = self.modifiers.clone();
        modifiers.sort();
        modifiers.dedup();
        let mut words: Vec<&str> = modifiers.into_iter().map(Modifier::word).collect();
        words.push(match self.key {
            "Enter" => "Return",
            "Backspace" => "Delete",
            "," => "Comma",
            "Up" => "Up Arrow",
            "Down" => "Down Arrow",
            "PageUp" => "Page Up",
            "PageDown" => "Page Down",
            "c" => "C",
            "f" => "F",
            "k" => "K",
            "o" => "O",
            "r" => "R",
            "s" => "S",
            other => other,
        });
        words.join(" ")
    }

    /// The combination as a GPUI keystroke (`cmd-shift-r`), for key
    /// bindings. GPUI's key names are the React names in lower case
    /// (`enter`, `backspace`, `escape`).
    pub fn keystroke(&self) -> String {
        let mut parts: Vec<String> = self
            .modifiers
            .iter()
            .map(|modifier| modifier.keystroke_name().to_owned())
            .collect();
        parts.push(self.key.to_ascii_lowercase());
        parts.join("-")
    }
}

fn key_glyph(key: &'static str) -> &'static str {
    match key {
        "Enter" => "↵",
        "Backspace" => "⌫",
        "Escape" => "Esc",
        "Up" => "↑",
        "Down" => "↓",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "c" => "C",
        "f" => "F",
        "k" => "K",
        "o" => "O",
        "r" => "R",
        "s" => "S",
        other => other,
    }
}

/// Every slot, in the order the host defines them.
pub const ALL_SLOTS: [ActionSlot; 6] = [
    ActionSlot::Primary,
    ActionSlot::Secondary,
    ActionSlot::Copy,
    ActionSlot::Reveal,
    ActionSlot::Delete,
    ActionSlot::OpenSettings,
];

/// The key that runs each slot's action.
pub fn slot_key(slot: ActionSlot) -> KeyCombo {
    use Modifier::{Command, Shift};
    let (modifiers, key) = match slot {
        ActionSlot::Primary => (vec![], "Enter"),
        ActionSlot::Secondary => (vec![Command], "Enter"),
        ActionSlot::Copy => (vec![Command], "c"),
        ActionSlot::Reveal => (vec![Command, Shift], "r"),
        ActionSlot::Delete => (vec![Command], "Backspace"),
        ActionSlot::OpenSettings => (vec![Command], ","),
    };
    KeyCombo { modifiers, key }
}

/// The key-context key the launcher sets while the selected entry fills
/// `slot`. Key bindings for the slot require it, so an unfilled slot
/// leaves its key to the search input.
pub fn slot_context_key(slot: ActionSlot) -> &'static str {
    match slot {
        ActionSlot::Primary => "slot_primary",
        ActionSlot::Secondary => "slot_secondary",
        ActionSlot::Copy => "slot_copy",
        ActionSlot::Reveal => "slot_reveal",
        ActionSlot::Delete => "slot_delete",
        ActionSlot::OpenSettings => "slot_open_settings",
    }
}

/// The slot's name on the control channel: its context key without the
/// `slot_` prefix.
pub fn slot_name(slot: ActionSlot) -> &'static str {
    slot_context_key(slot)
        .strip_prefix("slot_")
        .expect("every context key starts with slot_")
}

/// What the launcher shows for an action: the gadget's label, else the
/// slot's default, else the entry title. `primary` and `secondary` have no
/// default because their meaning differs per gadget.
pub fn action_label(action: &Action, entry_title: &str) -> String {
    if let Some(label) = &action.label {
        return label.clone();
    }
    let default = match action.slot {
        ActionSlot::Copy => Some("Copy"),
        ActionSlot::Reveal => Some("Reveal in Finder"),
        ActionSlot::Delete => Some("Delete"),
        ActionSlot::OpenSettings => Some("Open settings"),
        ActionSlot::Primary | ActionSlot::Secondary => None,
    };
    default.map_or_else(|| entry_title.to_owned(), str::to_owned)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub combo: KeyCombo,
    pub label: String,
}

/// The footer for a list entry: the primary action on the left, every
/// other filled slot on the right in the order the host sent them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FooterState {
    pub primary: Option<Hint>,
    pub hints: Vec<Hint>,
}

impl FooterState {
    pub fn for_entry(actions: &[Action], entry_title: &str) -> Self {
        let hint = |action: &Action| Hint {
            combo: slot_key(action.slot),
            label: action_label(action, entry_title),
        };
        Self {
            primary: actions
                .iter()
                .find(|action| action.slot == ActionSlot::Primary)
                .map(hint),
            hints: actions
                .iter()
                .filter(|action| action.slot != ActionSlot::Primary)
                .map(hint)
                .collect(),
        }
    }

    /// A footer with nothing to show is left out of the card.
    pub fn is_empty(&self) -> bool {
        self.primary.is_none() && self.hints.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_fall_back_to_slot_default_then_title() {
        let title = "Safari";
        assert_eq!(
            action_label(&Action::labeled(ActionSlot::Primary, "Open"), title),
            "Open"
        );
        assert_eq!(
            action_label(&Action::unlabeled(ActionSlot::Copy), title),
            "Copy"
        );
        assert_eq!(
            action_label(&Action::unlabeled(ActionSlot::Reveal), title),
            "Reveal in Finder"
        );
        assert_eq!(
            action_label(&Action::unlabeled(ActionSlot::Delete), title),
            "Delete"
        );
        assert_eq!(
            action_label(&Action::unlabeled(ActionSlot::OpenSettings), title),
            "Open settings"
        );
        assert_eq!(
            action_label(&Action::unlabeled(ActionSlot::Primary), title),
            "Safari"
        );
        assert_eq!(
            action_label(&Action::unlabeled(ActionSlot::Secondary), title),
            "Safari"
        );
        assert_eq!(
            action_label(&Action::labeled(ActionSlot::Copy, "Copy path"), title),
            "Copy path"
        );
    }

    #[test]
    fn footer_puts_primary_left_and_keeps_host_order_on_the_right() {
        let actions = [
            Action::unlabeled(ActionSlot::Copy),
            Action::labeled(ActionSlot::Secondary, "Reveal in Finder"),
            Action::labeled(ActionSlot::Primary, "Open"),
        ];
        let footer = FooterState::for_entry(&actions, "Safari");
        assert_eq!(
            footer.primary.as_ref().map(|hint| hint.label.as_str()),
            Some("Open")
        );
        let labels: Vec<_> = footer
            .hints
            .iter()
            .map(|hint| hint.label.as_str())
            .collect();
        assert_eq!(labels, ["Copy", "Reveal in Finder"]);
        assert!(!footer.is_empty());
    }

    #[test]
    fn footer_without_actions_is_empty() {
        assert!(FooterState::for_entry(&[], "x").is_empty());
        let only_hint = FooterState::for_entry(&[Action::unlabeled(ActionSlot::Copy)], "x");
        assert!(only_hint.primary.is_none());
        assert!(!only_hint.is_empty());
    }

    #[test]
    fn key_caps_use_macos_glyphs_in_menu_order() {
        assert_eq!(slot_key(ActionSlot::Primary).caps(), ["↵"]);
        assert_eq!(slot_key(ActionSlot::Secondary).caps(), ["⌘", "↵"]);
        assert_eq!(slot_key(ActionSlot::Copy).caps(), ["⌘", "C"]);
        // Declared as Cmd+Shift, shown as ⇧⌘.
        assert_eq!(slot_key(ActionSlot::Reveal).caps(), ["⇧", "⌘", "R"]);
        assert_eq!(slot_key(ActionSlot::Delete).caps(), ["⌘", "⌫"]);
        assert_eq!(slot_key(ActionSlot::OpenSettings).caps(), ["⌘", ","]);
        let repeated = KeyCombo {
            modifiers: vec![Modifier::Command, Modifier::Shift, Modifier::Command],
            key: "Escape",
        };
        assert_eq!(repeated.caps(), ["⇧", "⌘", "Esc"]);
    }

    #[test]
    fn navigation_keys_have_glyphs_and_spoken_names() {
        let key = |key| KeyCombo {
            modifiers: vec![],
            key,
        };
        assert_eq!(key("Up").caps(), ["↑"]);
        assert_eq!(key("PageDown").caps(), ["PgDn"]);
        assert_eq!(key("PageUp").caps(), ["PgUp"]);
        assert_eq!(key("Home").caps(), ["Home"]);
        assert_eq!(key("Up").spoken(), "Up Arrow");
        assert_eq!(key("PageUp").spoken(), "Page Up");
        assert_eq!(key("k").spoken(), "K");
        assert_eq!(key("PageUp").keystroke(), "pageup");
    }

    #[test]
    fn every_slot_has_its_own_context_key() {
        let mut keys: Vec<_> = ALL_SLOTS
            .iter()
            .map(|slot| slot_context_key(*slot))
            .collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), ALL_SLOTS.len());
    }

    #[test]
    fn slot_names_drop_the_context_prefix() {
        let names: Vec<&str> = ALL_SLOTS.iter().map(|slot| slot_name(*slot)).collect();
        assert_eq!(
            names,
            [
                "primary",
                "secondary",
                "copy",
                "reveal",
                "delete",
                "open_settings"
            ]
        );
    }

    #[test]
    fn keystrokes_use_gpui_names_in_declared_order() {
        let keystrokes: Vec<String> = ALL_SLOTS
            .iter()
            .map(|slot| slot_key(*slot).keystroke())
            .collect();
        assert_eq!(
            keystrokes,
            [
                "enter",
                "cmd-enter",
                "cmd-c",
                "cmd-shift-r",
                "cmd-backspace",
                "cmd-,"
            ]
        );
        let escape = KeyCombo {
            modifiers: Vec::new(),
            key: "Escape",
        };
        assert_eq!(escape.keystroke(), "escape");
    }

    #[test]
    fn combinations_are_spelled_out_for_a_screen_reader() {
        let spoken: Vec<String> = ALL_SLOTS
            .iter()
            .map(|slot| slot_key(*slot).spoken())
            .collect();
        assert_eq!(
            spoken,
            [
                "Return",
                "Command Return",
                "Command C",
                "Shift Command R",
                "Command Delete",
                "Command Comma"
            ]
        );
        let escape = KeyCombo {
            modifiers: Vec::new(),
            key: "Escape",
        };
        assert_eq!(escape.spoken(), "Escape");
    }
}
