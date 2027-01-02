// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What a call of a view may ask for
// =========================================================

use torchsnap_gadget_services::host_api::views::UpdateEntry;
use torchsnap_gadget_ui::{CallOrigin, Effect, Surface};

/// What a view call was, for the effects it may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewCall {
    /// Where the session of the call is shown.
    pub surface: Surface,
    pub entry: UpdateEntry,
    /// The call's batch held an event of the user's.
    pub stamped: bool,
    pub answers_input: bool,
    /// The host refused the tree the call sent.
    pub refused: bool,
}

impl ViewCall {
    /// How the console names the call.
    pub fn name(self) -> &'static str {
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser, true) => "open",
            (UpdateEntry::OpenUser, false) => "open without a user event",
            (UpdateEntry::Rebuild, _) => "rebuild",
            (UpdateEntry::Update, true) => "update with a user event",
            (UpdateEntry::Update, false) => "update without a user event",
        }
    }

    /// Whether the call may ask for `effect`. The `set-query` and `select`
    /// of a refused tree point into a tree the launcher never shows, so they
    /// go whatever the table says.
    pub fn allows(self, effect: &Effect) -> bool {
        let into_refused_tree =
            self.refused && matches!(effect, Effect::SetQuery(_) | Effect::Select(_));
        !into_refused_tree && effect.allowed_from(self.origin())
    }

    fn origin(self) -> CallOrigin {
        // A settings page has no query to answer, no list to select in and
        // no launcher to close or dismiss: what it can show is a message.
        if self.surface == Surface::Settings {
            return CallOrigin::ViewMessageOnly;
        }
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) if self.answers_input => {
                CallOrigin::ViewAnswering
            }
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) => CallOrigin::ViewUserEvent,
            (UpdateEntry::Rebuild, _) | (UpdateEntry::OpenUser, false) => {
                CallOrigin::ViewMessageOnly
            }
            (UpdateEntry::Update, false) => CallOrigin::ViewUnstampedUpdate,
        }
    }
}

#[cfg(test)]
#[path = "view_call_tests.rs"]
mod tests;
