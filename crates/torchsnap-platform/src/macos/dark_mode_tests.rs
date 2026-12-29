// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn setting_dark_mode_goes_to_the_appearance_preferences_of_system_events() {
    for (enabled, value) in [(true, "true"), (false, "false")] {
        let (program, arguments) = program_and_arguments(&set_command(enabled));
        assert_eq!(program, "/usr/bin/osascript");
        assert_eq!(
            arguments,
            [
                "-e".to_owned(),
                format!(
                    r#"tell application "System Events" to tell appearance preferences to set dark mode to {value}"#
                )
            ]
        );
    }
}

#[test]
fn only_the_value_dark_stands_for_the_dark_appearance() {
    assert!(is_dark(Some("Dark")));
    assert!(!is_dark(Some("Light")));
    assert!(!is_dark(None));
}
