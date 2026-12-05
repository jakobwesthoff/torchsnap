// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_ui_kit::Slot;

fn delete_of(title: &str) -> Confirmation {
    Confirmation {
        slot: Slot::Delete,
        label: "Delete".into(),
        title: title.into(),
        target: ConfirmTarget::ViewActionable {
            version: 3,
            path: "/#0/c/k".into(),
            key: "k".into(),
            shown: torchsnap_ui_kit::Primitive::from(
                torchsnap_ui_kit::primitives::DivProps::default(),
            ),
        },
    }
}

#[test]
fn the_question_names_the_action_and_the_stop() {
    assert_eq!(delete_of("Trip ideas").question(), "Delete: Trip ideas?");
}

/// The system commands' rows: "Empty Trash?", not "Empty: Empty
/// Trash?".
#[test]
fn a_title_that_starts_with_the_label_is_the_question_alone() {
    let ask = |label: &str, title: &str| {
        Confirmation {
            label: label.into(),
            ..delete_of(title)
        }
        .question()
    };
    assert_eq!(ask("Empty", "Empty Trash"), "Empty Trash?");
    assert_eq!(ask("Restart", "Restart"), "Restart?");
    assert_eq!(ask("shut down", "Shut Down"), "Shut Down?");
    // The label is a whole word of the title or no part of it.
    assert_eq!(ask("Delete", "Deleted items"), "Delete: Deleted items?");
    assert_eq!(ask("Log Out", "Log"), "Log Out: Log?");
}

#[test]
fn the_question_is_the_kits_dialog_in_danger_with_the_warning_icon_the_action_and_cancel() {
    use torchsnap_ui_kit::components::{Dialog, DialogAction, dialog};
    use torchsnap_ui_kit::text::Line;
    assert_eq!(
        delete_of("Trip ideas").dialog(),
        dialog(Dialog {
            key: "confirmation".into(),
            tone: torchsnap_ui_kit::tokens::Scale::Danger,
            icon: Some(torchsnap_ui_kit::Icon::HeroIcon(
                "exclamation-triangle".into()
            )),
            title: Line::sanitized("Delete: Trip ideas?"),
            message: None,
            confirm: DialogAction {
                label: Line::sanitized("Delete"),
                message: Answer::Confirm,
            },
            cancel: Some(DialogAction {
                label: Line::sanitized("Cancel"),
                message: Answer::Cancel,
            }),
        })
    );
}

#[test]
fn the_buttons_open_on_the_action_and_a_step_goes_round_the_two_both_ways() {
    let mut keys = ConfirmKeys::default();
    keys.open(&delete_of("Trip ideas"));
    assert_eq!(keys.selected(), Some(Answer::Confirm));
    for (forward, expected) in [
        (true, Answer::Cancel),
        (true, Answer::Confirm),
        (false, Answer::Cancel),
        (false, Answer::Confirm),
    ] {
        keys.step(forward);
        assert_eq!(keys.selected(), Some(expected), "forward: {forward}");
    }

    // A new question starts on its action again.
    keys.step(true);
    keys.open(&delete_of("Dune"));
    assert_eq!(keys.selected(), Some(Answer::Confirm));
}
