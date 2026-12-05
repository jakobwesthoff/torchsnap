// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `WelcomePort` over core's `WelcomeState`.

use torchsnap_updates::welcome::{Finish, WelcomeState};

use crate::ports::welcome::WelcomePort;

#[derive(Default)]
pub struct CoreWelcome {
    state: WelcomeState,
}

impl WelcomePort for CoreWelcome {
    fn ready_to_finish(&self, automatic_checks: bool) {
        self.state.ready_to_finish(automatic_checks);
    }

    fn not_ready(&self) {
        self.state.not_ready();
    }

    fn finish(&self) -> Option<Finish> {
        self.state.finish()
    }

    fn launcher_shortcut_pressed(&self) -> Option<Finish> {
        self.state.launcher_shortcut_pressed()
    }

    fn may_close(&self) -> bool {
        self.state.may_close()
    }

    fn closed(&self) {
        self.state.closed();
    }
}

#[cfg(test)]
#[path = "welcome_tests.rs"]
mod tests;
