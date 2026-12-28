// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The proof that the user ran a view's action or pressed a button of a
//! gadget's settings page.
//!
//! A view's action runs only through [`LauncherPort::activate`], which takes
//! a [`UserActivation`]. The one constructor takes the stamp of the user's
//! input, and clippy's `disallowed-methods` allows it only where the
//! launcher or a settings page handles a key press or a click, so no timer,
//! effect or gadget message can run an action the user did not ask for.
//!
//! [`LauncherPort::activate`]: crate::ports::launcher::LauncherPort::activate

use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

/// A key press or click that runs an action, by its interaction's stamp.
#[derive(Debug, Clone, Copy)]
pub struct UserActivation {
    stamp: UserStamp,
}

impl UserActivation {
    /// The activation of the user's input that took `stamp`.
    pub fn from_user_input(stamp: UserStamp) -> Self {
        Self { stamp }
    }

    pub fn stamp(&self) -> UserStamp {
        self.stamp
    }
}
