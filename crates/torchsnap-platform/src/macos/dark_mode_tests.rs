// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn a_statement_goes_to_the_appearance_preferences_of_system_events() {
    let (program, arguments) = program_and_arguments(&appearance("set dark mode to not dark mode"));

    assert_eq!(program, "/usr/bin/osascript");
    assert_eq!(
        arguments,
        [
            "-e",
            r#"tell application "System Events" to tell appearance preferences to set dark mode to not dark mode"#
        ]
    );
}
