// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::unix::system_tool::program_and_arguments;

#[test]
fn a_statement_goes_to_the_appearance_preferences_of_system_events() {
    let (program, arguments) = program_and_arguments(&appearance("set dark mode to true"));

    assert_eq!(program, "/usr/bin/osascript");
    assert_eq!(
        arguments,
        [
            "-e",
            r#"tell application "System Events" to tell appearance preferences to set dark mode to true"#
        ]
    );
}

#[test]
fn the_answer_of_system_events_reads_as_the_setting() {
    assert!(parse_enabled("true").expect("an AppleScript boolean"));
    assert!(!parse_enabled("false").expect("an AppleScript boolean"));
}

#[test]
fn an_answer_that_is_no_boolean_fails_with_the_answer() {
    let error = parse_enabled("missing value").expect_err("no boolean");

    assert_eq!(
        crate::error_summary::chain(&error),
        r#"DarkMode::is_enabled failed: System Events answered "missing value""#
    );
}
