// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget keys of 0.16
//
// The bundled gadgets of 0.16 declared camelCase setting keys. A value
// lives at `gadgets.<id>.<key>`, so each rename names the gadget it
// belongs to: another gadget may use the same word for its own key.
// =========================================================

use super::{Entries, rename_key};

/// (gadget id, old key, new key)
const RENAMES: &[(&str, &str, &str)] = &[
    ("calculator", "heuristicEnabled", "heuristic_enabled"),
    ("calculator", "historyEnabled", "history_enabled"),
    ("calculator", "retentionDays", "retention_days"),
    ("clipboard-manager", "retentionDays", "retention_days"),
    (
        "clipboard-manager",
        "bringToFrontOnPaste",
        "bring_to_front_on_paste",
    ),
    ("zerotier", "manualToken", "manual_token"),
];

pub(super) fn run(entries: &mut Entries) -> bool {
    RENAMES.iter().fold(false, |changed, (gadget, old, new)| {
        let (old, new) = (
            format!("gadgets.{gadget}.{old}"),
            format!("gadgets.{gadget}.{new}"),
        );
        rename_key(entries, &old, &new) || changed
    })
}

#[cfg(test)]
#[path = "gadget_keys_0_16_tests.rs"]
mod tests;
