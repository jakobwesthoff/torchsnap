// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Action slots as the user sees them: the key of each slot, its label,
//! and the footer built from an entry's filled slots. Ported from
//! `src/launcher/actionSlots.ts` and `src/keybindings/platform.ts` at
//! `548d921b` (macOS glyphs only).

use crate::ports::launcher::{Action, ActionSlot};
use torchsnap_ui::keys::{Combo, Modifiers};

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
pub fn slot_key(slot: ActionSlot) -> Combo {
    let command_shift = Modifiers {
        command: true,
        shift: true,
        ..Modifiers::NONE
    };
    let (modifiers, key) = match slot {
        ActionSlot::Primary => (Modifiers::NONE, "Enter"),
        ActionSlot::Secondary => (Modifiers::COMMAND, "Enter"),
        ActionSlot::Copy => (Modifiers::COMMAND, "C"),
        ActionSlot::Reveal => (command_shift, "R"),
        ActionSlot::Delete => (Modifiers::COMMAND, "Backspace"),
        ActionSlot::OpenSettings => (Modifiers::COMMAND, "Comma"),
    };
    Combo::new(modifiers, key)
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
    pub combo: Combo,
    /// A second key drawn after `combo`, for a pair such as Ctrl+D and
    /// Ctrl+U.
    pub also: Option<Combo>,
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
            also: None,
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
    fn keystrokes_use_gpui_names() {
        let keystrokes: Vec<Option<String>> = ALL_SLOTS
            .iter()
            .map(|slot| slot_key(*slot).keystroke())
            .collect();
        assert_eq!(
            keystrokes,
            [
                Some("enter".to_owned()),
                Some("cmd-enter".to_owned()),
                Some("cmd-c".to_owned()),
                Some("shift-cmd-r".to_owned()),
                Some("cmd-backspace".to_owned()),
                Some("cmd-,".to_owned()),
            ]
        );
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
    }
}
