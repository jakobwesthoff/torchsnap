// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stamp of a user interaction, which the host, the views and the
//! gadget contract all carry. It lives in a module of its own so that none
//! of them has to reach into another one for it.

/// A user interaction with the launcher (a key press, a typed character, a
/// shortcut), numbered by the app. A call a gadget runs for the user carries
/// its stamp, and so do the requests that call starts, until
/// [`UserStamp::LIFETIME`] after the interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserStamp {
    pub value: u64,
    pub user_event_at: std::time::Instant,
}

impl UserStamp {
    /// How long an interaction lends its stamp to the requests it caused:
    /// the longest a gadget's command may run, so any request's result can
    /// still `show-message` or `dismiss`. The launcher acts on those only
    /// while it is shown and no later interaction happened, which keeps a
    /// late one from reaching a launcher the user went on in. The window is
    /// for those two effects only; a check that an opener or clipboard call
    /// answers a user action needs a short window of its own.
    pub const LIFETIME: std::time::Duration = std::time::Duration::from_secs(30 * 60);

    pub fn is_alive(&self, now: std::time::Instant) -> bool {
        now.saturating_duration_since(self.user_event_at) <= Self::LIFETIME
    }
}

#[cfg(test)]
#[path = "user_stamp_tests.rs"]
mod tests;
