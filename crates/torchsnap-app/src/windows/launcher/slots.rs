// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Action slots as the user sees them: the key of each slot and its label.

use gpui::OperatingSystem;

use crate::ports::launcher::Action;
use torchsnap_ui::keys::{Combo, Modifiers, PhysicalKey};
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

/// The slot called `name` on the control channel.
pub fn slot_named(name: &str) -> Option<Slot> {
    ALL_SLOTS.into_iter().find(|slot| slot_name(*slot) == name)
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

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;
