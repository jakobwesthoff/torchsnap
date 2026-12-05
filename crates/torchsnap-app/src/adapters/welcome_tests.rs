// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
