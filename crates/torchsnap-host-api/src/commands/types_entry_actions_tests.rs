// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn unlabeled(command: u32) -> Option<Action<u32>> {
    Some(Action::unlabeled(command))
}

fn all_slots() -> EntryActions<u32> {
    EntryActions {
        copy: unlabeled(3),
        reveal: unlabeled(4),
        delete: Some(Action::labeled("Forget", 5)),
        open_settings: unlabeled(6),
        ..EntryActions::new().secondary("Leave", 2).primary("Join", 1)
    }
}

#[test]
fn empty_actions_have_no_slots() {
    let actions = EntryActions::<u32>::new();
    assert_eq!(actions.iter().count(), 0);
    assert!(actions.get(Slot::Primary).is_none());
}

#[test]
fn get_returns_the_action_in_each_slot() {
    let actions = all_slots();
    for (slot, command) in [
        (Slot::Primary, 1),
        (Slot::Secondary, 2),
        (Slot::Copy, 3),
        (Slot::Reveal, 4),
        (Slot::Delete, 5),
        (Slot::OpenSettings, 6),
    ] {
        assert_eq!(
            actions.get(slot).map(|a| a.command),
            Some(command),
            "{slot:?}"
        );
    }
}

#[test]
fn iter_lists_filled_slots_in_slot_order() {
    let actions = EntryActions {
        delete: unlabeled(5),
        ..EntryActions::new().primary("Join", 1)
    };
    let slots: Vec<Slot> = actions.iter().map(|(slot, _)| slot).collect();
    assert_eq!(slots, [Slot::Primary, Slot::Delete]);
}

#[test]
fn builder_labels_primary_and_secondary() {
    let actions = all_slots();
    assert_eq!(actions.primary, Some(Action::labeled("Join", 1)));
    assert_eq!(actions.secondary, Some(Action::labeled("Leave", 2)));
    assert_eq!(actions.copy, unlabeled(3));
}

#[test]
fn try_map_converts_every_command_and_keeps_labels() {
    let mapped = all_slots()
        .try_map(|n| Ok::<_, ()>(n.to_string()))
        .expect("all convert");
    assert_eq!(
        mapped.delete,
        Some(Action::labeled("Forget", "5".to_string()))
    );
    assert_eq!(mapped.iter().count(), 6);
}

#[test]
fn try_map_keeps_which_actions_cannot_be_undone() {
    let mapped = all_slots()
        .destructive(Slot::Delete)
        .try_map(|n| Ok::<_, ()>(n.to_string()))
        .expect("all convert");
    let destructive: Vec<Slot> = mapped
        .iter()
        .filter(|(_, action)| action.destructive)
        .map(|(slot, _)| slot)
        .collect();
    assert_eq!(destructive, [Slot::Delete]);
}

#[test]
fn marking_a_slot_destructive_marks_only_that_filled_slot() {
    let actions = EntryActions::new()
        .primary("Join", 1)
        .destructive(Slot::Primary)
        .destructive(Slot::Copy);
    assert_eq!(
        actions.primary,
        Some(Action::labeled("Join", 1).destructive())
    );
    assert!(actions.copy.is_none(), "an empty slot stays empty");
    assert!(!Action::labeled("Join", 1).destructive);
    assert!(!Action::unlabeled(1).destructive);
}

#[test]
fn marking_each_slot_destructive_touches_that_slot_only() {
    for slot in [
        Slot::Primary,
        Slot::Secondary,
        Slot::Copy,
        Slot::Reveal,
        Slot::Delete,
        Slot::OpenSettings,
    ] {
        let marked: Vec<Slot> = all_slots()
            .destructive(slot)
            .iter()
            .filter(|(_, action)| action.destructive)
            .map(|(slot, _)| slot)
            .collect();
        assert_eq!(marked, [slot]);
    }
}

#[test]
fn each_slot_converts_to_the_model_slot_of_the_same_name() {
    use torchsnap_gadget_ui::Slot as Model;
    for (slot, model) in [
        (Slot::Primary, Model::Primary),
        (Slot::Secondary, Model::Secondary),
        (Slot::Copy, Model::Copy),
        (Slot::Reveal, Model::Reveal),
        (Slot::Delete, Model::Delete),
        (Slot::OpenSettings, Model::OpenSettings),
    ] {
        assert_eq!(Model::from(slot), model, "{slot:?}");
    }
}

#[test]
fn try_map_fails_when_one_command_fails() {
    let result = all_slots().try_map(|n| if n == 4 { Err("bad") } else { Ok(n) });
    assert_eq!(result, Err("bad"));
}
