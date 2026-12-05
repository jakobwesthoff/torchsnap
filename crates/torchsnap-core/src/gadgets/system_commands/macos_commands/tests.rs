// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn run_tool_succeeds_on_zero_exit() {
    run_tool(&mut Command::new("true"), "run true").expect("true exits 0");
}

#[test]
fn run_tool_fails_on_non_zero_exit_with_stderr() {
    let err = run_tool(
        Command::new("sh").args(["-c", "echo 'no drive found' >&2; exit 3"]),
        "eject disc via drutil",
    )
    .expect_err("exit 3 is a failure");
    let message = format!("{err:#}");
    assert!(message.contains("eject disc via drutil"), "{message}");
    assert!(message.contains("exit status: 3"), "{message}");
    assert!(message.contains("no drive found"), "{message}");
}

#[test]
fn run_tool_fails_when_the_tool_is_missing() {
    let err = run_tool(
        &mut Command::new("torchsnap-test-no-such-tool"),
        "run a missing tool",
    )
    .expect_err("spawn fails");
    assert!(format!("{err:#}").contains("run a missing tool"));
}
