// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stack of a record written through core's `console::Log`, as the log
//! file shows it. Core captures it inside the collector, so the capture
//! frames lie on top of the code that logged. The test lives outside both
//! crates so that the logging code sits in a different file than the code
//! under test, as it does in the app. The process holds one test: the log
//! file is attached once per process.

use torchsnap_app::logging::log::{attach_file, init, mirror_records};
use torchsnap_base::console::{Collector, Level};

/// The first frame of the `stack=` field of the file line that carries
/// `message`.
fn first_frame_of(text: &str, message: &str) -> String {
    let line = text
        .lines()
        .find(|line| line.contains(message))
        .unwrap_or_else(|| panic!("a line for {message}: {text}"));
    let (_, stack) = line.rsplit_once(" stack=").expect("a line with a stack");
    stack.split(" | ").next().expect("a frame").to_owned()
}

#[test]
fn the_file_stack_of_a_console_log_record_starts_at_the_logging_code() {
    let dir = tempfile::tempdir().expect("a temp dir");
    init();
    attach_file(dir.path());
    // The console is off: the records reach the file through the mirror
    // only, as they do for a user who never opens the console.
    let collector = Collector::new(false);
    mirror_records(&collector);
    let log = collector.log();

    log.write(
        Level::Error,
        "test.direct",
        "a record written directly",
        Vec::new(),
        None,
    );
    // The file's writer resolves the stack of the first record, and a
    // capture declines while any thread resolves: the second record waits
    // for the writer to finish.
    log::logger().flush();
    log.op("test.operation")
        .fail("an operation failed", &"its cause");

    log::logger().flush();
    let text = std::fs::read_to_string(dir.path().join("torchsnap.log")).expect("the file");
    let here = "the_file_stack_of_a_console_log_record_starts_at_the_logging_code";
    let direct = first_frame_of(&text, "a record written directly");
    assert!(
        direct.contains(here),
        "the stack of a direct write starts at the logging code: {direct}"
    );
    let operation = first_frame_of(&text, "an operation failed");
    assert!(
        operation.contains(here),
        "the stack of a failed operation starts at the logging code: {operation}"
    );
}
