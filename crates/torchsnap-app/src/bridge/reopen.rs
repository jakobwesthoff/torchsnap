// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A click on the app in Finder or the Dock while it runs shows the
//! launcher. AppKit reports it only when no Torchsnap window is open.

use gpui::{App, Application};

use super::main_thread::MainThread;

/// Registers the handler on the application builder (start step 5).
pub fn on_reopen(application: Application) -> Application {
    application.on_reopen(handle_reopen);
    application
}

/// Posts the show to the foreground queue rather than showing here, since
/// AppKit calls this from inside its own event handling. An event that
/// arrives before `MainThread` exists (start step 9) is dropped: the start
/// shows what it has to show by itself.
fn handle_reopen(cx: &mut App) {
    let Some(main_thread) = cx.try_global::<MainThread>() else {
        return;
    };
    main_thread.post(crate::actions::show_launcher);
}

#[cfg(test)]
#[path = "reopen_tests.rs"]
mod tests;
