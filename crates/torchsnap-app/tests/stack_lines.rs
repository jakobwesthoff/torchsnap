// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stack a file line ends with, taken from real captures. The test
//! lives outside the crate so that the code under test and the code that
//! calls it sit in different files, as they do in the app.

use torchsnap_app::logging::log::{attach_file, file_stack, init};
use torchsnap_base::console::Stack;

/// The first frame of the `stack=` field at the end of a file line.
fn first_frame(line: &str) -> &str {
    let (_, stack) = line.rsplit_once(" stack=").expect("a line with a stack");
    stack.split(" | ").next().expect("a frame")
}

#[test]
fn a_real_stack_starts_at_the_code_that_captured_or_logged() {
    // The capture and the resolution share a lock in std, and the test
    // binary holds one test: nothing else resolves meanwhile.
    let stack = file_stack(&Stack::capture_unbudgeted().text());
    let first = stack.split(" | ").next().expect("a frame");
    assert!(
        first.contains("a_real_stack_starts_at_the_code_that_captured_or_logged"),
        "the stack starts at the capturing code: {stack}"
    );

    let dir = tempfile::tempdir().expect("a temp dir");
    init();
    attach_file(dir.path());

    log::error!("an error from the test");

    log::logger().flush();
    let text = std::fs::read_to_string(dir.path().join("torchsnap.log")).expect("the file");
    let line = text.lines().next().expect("a line");
    let first = first_frame(line);
    assert!(
        first.contains("a_real_stack_starts_at_the_code_that_captured_or_logged"),
        "the stack starts at the logging code: {line}"
    );
}
