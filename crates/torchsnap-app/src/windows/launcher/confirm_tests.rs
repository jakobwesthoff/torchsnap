// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn delete_of(title: &str) -> Confirmation {
    Confirmation {
        slot: ActionSlot::Delete,
        label: "Delete".into(),
        title: title.into(),
        target: ConfirmTarget::ViewStop {
            version: 3,
            path: "/c/i0".into(),
            stop: StopKey::Item("k".into()),
            fingerprint: Some(7),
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
