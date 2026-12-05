// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_script_answers_with_its_trimmed_output() {
    let answer = MacScripts
        .run_apple_script(r#"return "torchsnap""#)
        .expect("osascript runs a plain expression");

    assert_eq!(answer, "torchsnap");
}

#[test]
fn a_script_that_fails_names_what_osascript_said() {
    let error = MacScripts
        .run_apple_script("this is not AppleScript (")
        .expect_err("osascript refuses the script");

    assert!(
        error.to_string().contains("Scripts::run_apple_script"),
        "{error}"
    );
}
