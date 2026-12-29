// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn locking_turns_the_display_off_through_the_system_tool() {
    assert_eq!(
        program_and_arguments(&lock_screen_command()),
        (
            "/usr/bin/pmset".to_owned(),
            vec!["displaysleepnow".to_owned()]
        )
    );
}

#[test]
fn sleep_goes_through_the_system_tool() {
    assert_eq!(
        program_and_arguments(&sleep_command()),
        ("/usr/bin/pmset".to_owned(), vec!["sleepnow".to_owned()])
    );
}

#[test]
fn restart_shut_down_and_log_out_each_send_their_own_request_to_system_events() {
    for (command, request) in [
        (restart_command(), "restart"),
        (shut_down_command(), "shut down"),
        (log_out_command(), "log out"),
    ] {
        assert_eq!(
            program_and_arguments(&command),
            (
                "/usr/bin/osascript".to_owned(),
                vec![
                    "-e".to_owned(),
                    format!(r#"tell application "System Events" to {request}"#)
                ]
            )
        );
    }
}
