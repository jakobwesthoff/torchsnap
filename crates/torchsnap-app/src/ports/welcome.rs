// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `WelcomePort`, the welcome window's way into core's welcome state:
//! whether the last page shows, whether the window may close, and the
//! finish that ends the welcome.
//!
//! The stored revision and the update answer are settings. They go through
//! `SettingsModel`, the app's only settings writer, so this port holds no
//! storage.

use torchsnap_updates::welcome::Finish;

pub trait WelcomePort: Send + Sync + 'static {
    /// The last page shows, with the answer to automatic update checks.
    fn ready_to_finish(&self, automatic_checks: bool);

    /// The user went back from the last page.
    fn not_ready(&self);

    /// Ends the welcome from the "Open the launcher" link. `None` unless
    /// the last page shows.
    fn finish(&self) -> Option<Finish>;

    /// The launcher shortcut was pressed. `Some` on the last page, where
    /// the press finishes the welcome and must not toggle the launcher.
    fn launcher_shortcut_pressed(&self) -> Option<Finish>;

    /// Whether the window may close now: only once it finished.
    fn may_close(&self) -> bool;

    /// The window is gone; a reopened one starts over.
    fn closed(&self);
}
