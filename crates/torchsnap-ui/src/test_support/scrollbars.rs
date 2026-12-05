// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The system's answer to whether idle scrollbars hide, for window tests.
//! GPUI's test platform always says no.

use std::cell::Cell;

thread_local! {
    /// What the scrollbars take for the system's answer; `None` asks GPUI.
    static SYSTEM_HIDES_SCROLLBARS: Cell<Option<bool>> = const { Cell::new(None) };
}

/// The answer a test gave, if one is in force on this thread.
pub(crate) fn answer() -> Option<bool> {
    SYSTEM_HIDES_SCROLLBARS.get()
}

/// Answers for the system whether idle scrollbars hide, until dropped,
/// so a failing test leaves the next one on this thread GPUI's answer.
pub struct SystemScrollbars;

impl SystemScrollbars {
    #[must_use = "the answer holds only until the guard drops"]
    pub fn hiding(hides: bool) -> Self {
        SYSTEM_HIDES_SCROLLBARS.set(Some(hides));
        Self
    }
}

impl Drop for SystemScrollbars {
    fn drop(&mut self) {
        SYSTEM_HIDES_SCROLLBARS.set(None);
    }
}
