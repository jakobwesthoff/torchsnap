// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings window's keys.

use torchsnap_ui::actions::focus_keys;
use torchsnap_ui::key_table::KeyTable;

use super::CONTEXT;

/// Tab and Shift+Tab. The pages' own keys come with their components.
pub fn keys() -> KeyTable {
    focus_keys(CONTEXT)
}
