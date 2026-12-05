// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A click on the app in Finder or the Dock while it runs.
//!
//! TODO: post to `MainThread` and show the launcher; drop an event that
//! arrives before `MainThread` exists (F6).

use gpui::Application;

/// Registers the handler on the application builder.
pub fn on_reopen(application: Application) -> Application {
    application
}
