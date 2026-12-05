// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Files and URLs the system opens with Torchsnap, buffered until the
//! install model takes them.
//!
//! TODO: `OpenIntake` with buffer and attach, fed by `on_open_urls` and the
//! single-instance forwarder (F6).

use gpui::Application;

/// Registers the intake on the application builder.
pub fn register(application: Application) -> Application {
    application
}
