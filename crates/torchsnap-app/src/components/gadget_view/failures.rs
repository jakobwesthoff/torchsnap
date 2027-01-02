// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the user reads when a gadget's view fails. The launcher puts the
//! gadget's name in front of these sentences, and the settings page shows
//! them under the item of the view.

use std::fmt::Display;

use crate::ports::launcher::EndReason;

/// The view did not open.
pub(crate) fn not_opened(reason: impl Display) -> String {
    format!("Could not open the view: {reason}")
}

/// The host refused the tree the view answered with.
pub(crate) fn not_shown(reason: impl Display) -> String {
    format!("Could not show the view: {reason}")
}

/// The view answered an update with an error. It stays open.
pub(crate) fn not_updated(reason: impl Display) -> String {
    format!("Could not update the view: {reason}")
}

/// The view ended without the user closing it. A gadget the user turned off
/// says nothing.
pub(crate) fn ended(reason: EndReason) -> Option<&'static str> {
    match reason {
        EndReason::Disabled => None,
        EndReason::Crashed => Some("The gadget stopped working"),
        EndReason::Failed => Some("Could not continue the view"),
    }
}

#[cfg(test)]
#[path = "failures_tests.rs"]
mod tests;
