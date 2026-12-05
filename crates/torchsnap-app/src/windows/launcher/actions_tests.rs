// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn only_enter_is_bound_without_a_filled_slot() {
    let contexts: Vec<String> = ALL_SLOTS.map(slot_binding_context).into();
    assert_eq!(
        contexts,
        [
            "Launcher && !content_focus",
            "Launcher && slot_secondary",
            "Launcher && slot_copy",
            "Launcher && slot_reveal",
            "Launcher && slot_delete",
            "Launcher && slot_open_settings",
        ]
    );
}
