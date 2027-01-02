// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Action slots as the user sees them: the key of each slot, its label,
//! and the footer built from an entry's filled slots. Ported from
//! `src/launcher/actionSlots.ts` and `src/keybindings/platform.ts` at
//! `7181e771` (macOS glyphs only).

use gpui::OperatingSystem;

use crate::ports::launcher::Action;
use torchsnap_ui::keys::{Combo, Modifiers, PhysicalKey};
use torchsnap_ui::layout::HintAction;
use torchsnap_ui_kit::Slot;

/// Runs one slot of the selected entry. Its keys are `slot_keys`, which
/// the launcher's key rule matches, and a click on the slot's hint in the
/// footer runs it too.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct RunSlot(pub Slot);

/// Every slot, in the order the host defines them.
pub const ALL_SLOTS: [Slot; 6] = [
    Slot::Primary,
    Slot::Secondary,
    Slot::Copy,
    Slot::Reveal,
    Slot::Delete,
    Slot::OpenSettings,
];

/// The key that runs each slot's action on `os`: Cmd on macOS and Ctrl
/// on Linux with the same keys.
pub fn slot_key(slot: Slot, os: OperatingSystem) -> Combo {
    let standard = Modifiers::cmd_or_ctrl(os);
    let standard_shift = Modifiers {
        shift: true,
        ..standard
    };
    let (modifiers, key) = match slot {
        Slot::Primary => (Modifiers::NONE, PhysicalKey::Enter),
        Slot::Secondary => (standard, PhysicalKey::Enter),
        Slot::Copy => (standard, PhysicalKey::Letter('C')),
        Slot::Reveal => (standard_shift, PhysicalKey::Letter('R')),
        Slot::Delete => (standard, PhysicalKey::Backspace),
        Slot::OpenSettings => (standard, PhysicalKey::Comma),
    };
    Combo::new(modifiers, key)
}

/// The key-context key the launcher sets while the selected entry fills
/// `slot`. Key bindings for the slot require it, so an unfilled slot
/// leaves its key to the search input.
pub fn slot_context_key(slot: Slot) -> &'static str {
    match slot {
        Slot::Primary => "slot_primary",
        Slot::Secondary => "slot_secondary",
        Slot::Copy => "slot_copy",
        Slot::Reveal => "slot_reveal",
        Slot::Delete => "slot_delete",
        Slot::OpenSettings => "slot_open_settings",
    }
}

/// The slot's name on the control channel: its context key without the
/// `slot_` prefix.
pub fn slot_name(slot: Slot) -> &'static str {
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
        Slot::Copy => Some("Copy"),
        Slot::Reveal => Some("Reveal in Finder"),
        Slot::Delete => Some("Delete"),
        Slot::OpenSettings => Some("Open settings"),
        Slot::Primary | Slot::Secondary => None,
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
    /// What a click on the hint runs, where the footer lists it as hidden.
    pub action: Option<HintAction>,
}

/// The footer for a list entry: the primary action on the left, every
/// other filled slot on the right in the order the host sent them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FooterState {
    pub primary: Option<Hint>,
    pub hints: Vec<Hint>,
}

impl FooterState {
    /// The footer with the slot keys of `os`.
    pub fn for_entry(actions: &[Action], entry_title: &str, os: OperatingSystem) -> Self {
        let hint = |action: &Action| Hint {
            combo: slot_key(action.slot, os),
            also: None,
            label: action_label(action, entry_title),
            action: Some(HintAction::new(RunSlot(action.slot))),
        };
        Self {
            primary: actions
                .iter()
                .find(|action| action.slot == Slot::Primary)
                .map(hint),
            hints: actions
                .iter()
                .filter(|action| action.slot != Slot::Primary)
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
#[path = "slots_tests.rs"]
mod tests;
