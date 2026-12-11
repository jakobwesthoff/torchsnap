// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use gpui::OperatingSystem::{Linux, Mac};
use torchsnap_ui_kit::Slot;

#[test]
fn labels_fall_back_to_slot_default_then_title() {
    let title = "Safari";
    assert_eq!(
        action_label(&Action::labeled(Slot::Primary, "Open"), title),
        "Open"
    );
    assert_eq!(action_label(&Action::unlabeled(Slot::Copy), title), "Copy");
    assert_eq!(
        action_label(&Action::unlabeled(Slot::Reveal), title),
        "Reveal in Finder"
    );
    assert_eq!(
        action_label(&Action::unlabeled(Slot::Delete), title),
        "Delete"
    );
    assert_eq!(
        action_label(&Action::unlabeled(Slot::OpenSettings), title),
        "Open settings"
    );
    assert_eq!(
        action_label(&Action::unlabeled(Slot::Primary), title),
        "Safari"
    );
    assert_eq!(
        action_label(&Action::unlabeled(Slot::Secondary), title),
        "Safari"
    );
    assert_eq!(
        action_label(&Action::labeled(Slot::Copy, "Copy path"), title),
        "Copy path"
    );
}

#[test]
fn footer_puts_primary_left_and_keeps_host_order_on_the_right() {
    let actions = [
        Action::unlabeled(Slot::Copy),
        Action::labeled(Slot::Secondary, "Reveal in Finder"),
        Action::labeled(Slot::Primary, "Open"),
    ];
    let footer = FooterState::for_entry(&actions, "Safari", Mac);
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
    assert!(FooterState::for_entry(&[], "x", Mac).is_empty());
    let only_hint = FooterState::for_entry(&[Action::unlabeled(Slot::Copy)], "x", Mac);
    assert!(only_hint.primary.is_none());
    assert!(!only_hint.is_empty());
}

#[test]
fn key_caps_use_macos_glyphs_in_menu_order() {
    assert_eq!(slot_key(Slot::Primary, Mac).caps(Mac), ["↵"]);
    assert_eq!(slot_key(Slot::Secondary, Mac).caps(Mac), ["⌘", "↵"]);
    assert_eq!(slot_key(Slot::Copy, Mac).caps(Mac), ["⌘", "C"]);
    // Declared as Cmd+Shift, shown as ⇧⌘.
    assert_eq!(slot_key(Slot::Reveal, Mac).caps(Mac), ["⇧", "⌘", "R"]);
    assert_eq!(slot_key(Slot::Delete, Mac).caps(Mac), ["⌘", "⌫"]);
    assert_eq!(slot_key(Slot::OpenSettings, Mac).caps(Mac), ["⌘", ","]);
}

#[test]
fn on_linux_the_slot_keys_hold_ctrl() {
    let keystrokes: Vec<Option<String>> = ALL_SLOTS
        .iter()
        .map(|slot| slot_key(*slot, Linux).keystroke())
        .collect();
    assert_eq!(
        keystrokes,
        [
            Some("enter".to_owned()),
            Some("ctrl-enter".to_owned()),
            Some("ctrl-c".to_owned()),
            Some("ctrl-shift-r".to_owned()),
            Some("ctrl-backspace".to_owned()),
            Some("ctrl-,".to_owned()),
        ]
    );
    assert_eq!(
        slot_key(Slot::Reveal, Linux).caps(Linux),
        ["Ctrl", "Shift", "R"]
    );
    assert_eq!(
        slot_key(Slot::Delete, Linux).spoken(Linux),
        "Control Backspace"
    );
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
        .map(|slot| slot_key(*slot, Mac).keystroke())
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
        .map(|slot| slot_key(*slot, Mac).spoken(Mac))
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

#[test]
fn every_hint_of_an_entry_runs_its_slot_on_a_click() {
    let actions = [
        Action::labeled(Slot::Primary, "Open"),
        Action::unlabeled(Slot::Copy),
        Action::unlabeled(Slot::Delete),
    ];
    let footer = FooterState::for_entry(&actions, "Safari", Mac);
    assert_eq!(
        footer.primary.expect("a primary hint").action,
        Some(HintAction::new(RunSlot(Slot::Primary)))
    );
    let runs: Vec<_> = footer
        .hints
        .iter()
        .map(|hint| hint.action.clone())
        .collect();
    assert_eq!(
        runs,
        [
            Some(HintAction::new(RunSlot(Slot::Copy))),
            Some(HintAction::new(RunSlot(Slot::Delete)))
        ]
    );
}
