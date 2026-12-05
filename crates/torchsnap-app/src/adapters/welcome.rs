// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `WelcomePort` over core's `WelcomeState`.

use torchsnap_core::welcome::{Finish, WelcomeState};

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
mod tests {
    use super::*;

    // The rules are core's and are tested there. These pin that every
    // method reaches the state.
    #[test]
    fn the_port_drives_the_core_state() {
        let port = CoreWelcome::default();
        assert_eq!(port.finish(), None);
        assert!(!port.may_close());

        port.ready_to_finish(false);
        assert_eq!(
            port.launcher_shortcut_pressed(),
            Some(Finish {
                automatic_checks: false
            })
        );
        assert!(port.may_close());

        port.closed();
        assert!(!port.may_close());

        port.ready_to_finish(true);
        port.not_ready();
        assert_eq!(port.finish(), None);

        port.ready_to_finish(true);
        assert_eq!(
            port.finish(),
            Some(Finish {
                automatic_checks: true
            })
        );
    }
}
