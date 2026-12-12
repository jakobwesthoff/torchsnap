// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::error_summary::chain;
use crate::unix::system_tool::run;

#[test]
fn a_script_answers_with_its_trimmed_output() {
    let answer = run("test", apple_script(r#"return "torchsnap""#))
        .expect("osascript runs a plain expression");

    assert_eq!(answer, "torchsnap");
}

#[test]
fn a_script_that_fails_names_what_osascript_said() {
    let error = run("test", apple_script("this is not AppleScript ("))
        .expect_err("osascript refuses the script");

    let text = chain(&error);
    assert!(text.contains("test failed"), "{text}");
    assert!(text.contains("/usr/bin/osascript failed"), "{text}");
}
