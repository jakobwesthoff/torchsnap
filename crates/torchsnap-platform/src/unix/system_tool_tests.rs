// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use crate::error_summary::chain;

#[test]
fn a_tool_that_succeeds_answers_with_its_trimmed_output() {
    let mut command = Command::new("sh");
    command.args(["-c", "printf '  dark\\n'"]);

    let output = run("DarkMode::toggle", command).expect("sh exits 0");

    assert_eq!(output, "dark");
}

#[test]
fn a_tool_that_fails_names_the_operation_the_tool_its_exit_and_its_stderr() {
    let mut command = Command::new("sh");
    command.args(["-c", "echo 'no drive found' >&2; exit 3"]);

    let error = run("DiscDrive::eject", command).expect_err("exit 3 is a failure");

    let text = chain(&error);
    assert!(text.contains("DiscDrive::eject failed"), "{text}");
    assert!(text.contains("sh failed"), "{text}");
    assert!(text.contains("exit status: 3"), "{text}");
    assert!(text.contains("no drive found"), "{text}");
}

#[test]
fn a_failure_shows_the_tool_without_its_folder_and_no_empty_reason() {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "exit 1"]);

    let error = run("UserSession::lock_screen", command).expect_err("exit 1 is a failure");

    assert_eq!(error.into_cause().to_string(), "sh failed (exit status: 1)");
}

#[test]
fn a_tool_that_cannot_start_names_the_operation_and_the_tool() {
    let command = Command::new("torchsnap-test-no-such-tool");

    let error = run("Trash::empty", command).expect_err("the tool is missing");

    let text = chain(&error);
    assert!(text.contains("Trash::empty failed"), "{text}");
    assert!(
        text.contains("could not start torchsnap-test-no-such-tool"),
        "{text}"
    );
}
