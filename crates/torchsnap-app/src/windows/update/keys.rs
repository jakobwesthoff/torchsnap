// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update window's actions and keys.

use gpui::actions;
use torchsnap_ui::actions::focus_keys;
use torchsnap_ui::key_table::{KeyTable, all};

use super::CONTEXT;

actions!(
    update_window,
    [
        /// Closes the window.
        Dismiss,
        /// Presses the button of the phase that Return stands for.
        PressPrimary,
    ]
);

#[rustfmt::skip]
pub fn keys() -> KeyTable {
    focus_keys(CONTEXT).append(
        KeyTable::new()
            .bind(all("escape"), Dismiss,      Some(CONTEXT))
            .bind(all("enter"),  PressPrimary, Some(CONTEXT)),
    )
}
