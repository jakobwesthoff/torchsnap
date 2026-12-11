// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The commands `MacOpener` runs. How they run under a limit is
//! `unix::open_runner`'s, whose tests run on every Unix.

use std::os::unix::ffi::OsStrExt as _;

use super::*;

/// The program and the arguments of the only command in `commands`.
fn program_and_arguments(commands: Vec<Command>) -> (String, Vec<Vec<u8>>) {
    let [command]: [Command; 1] = commands.try_into().expect("one command");
    (
        command.get_program().to_string_lossy().into_owned(),
        command
            .get_args()
            .map(|argument| argument.as_bytes().to_vec())
            .collect(),
    )
}

#[test]
fn the_open_program_is_the_system_tool_by_absolute_path() {
    assert_eq!(OPEN_PROGRAM, "/usr/bin/open");
    let (program, _) = program_and_arguments(open_commands("https://example.org"));
    assert_eq!(program, OPEN_PROGRAM);
}

#[test]
fn a_url_that_looks_like_an_option_follows_the_end_of_options_marker() {
    let (_, arguments) = program_and_arguments(open_commands("-aTerminal"));
    assert_eq!(arguments, [b"--".to_vec(), b"-aTerminal".to_vec()]);
}

#[test]
fn a_path_that_looks_like_an_option_follows_the_end_of_options_marker() {
    let (_, arguments) = program_and_arguments(open_commands(Path::new("-bcom.apple.Terminal")));
    assert_eq!(
        arguments,
        [b"--".to_vec(), b"-bcom.apple.Terminal".to_vec()]
    );
}

#[test]
fn revealing_a_path_keeps_its_option_before_the_end_of_options_marker() {
    let (program, arguments) =
        program_and_arguments(vec![reveal_command(Path::new("-bcom.apple.Terminal"))]);
    assert_eq!(program, OPEN_PROGRAM);
    assert_eq!(
        arguments,
        [
            b"-R".to_vec(),
            b"--".to_vec(),
            b"-bcom.apple.Terminal".to_vec()
        ]
    );
}

#[test]
fn a_path_that_is_no_utf8_text_reaches_the_program_byte_for_byte() {
    let path = Path::new(OsStr::from_bytes(b"/tmp/caf\xe9-\xff"));
    let (_, arguments) = program_and_arguments(open_commands(path));
    assert_eq!(arguments, [b"--".to_vec(), b"/tmp/caf\xe9-\xff".to_vec()]);
}

fn failure_text(error: PlatformError) -> String {
    error.into_cause().to_string()
}

// The real `/usr/bin/open` answers an argument after `--` that names no
// file with a failure and opens nothing.
#[test]
fn the_trait_methods_run_the_system_open_and_report_its_exit_status() {
    let missing = Path::new("/nonexistent/torchsnap-opener-test");

    for error in [
        MacOpener.open_path(missing, &OpenLimit::none()),
        MacOpener.reveal_path(missing, &OpenLimit::none()),
        MacOpener.open_url("-aTorchsnapNoSuchApplication", &OpenLimit::none()),
    ] {
        let text = failure_text(error.expect_err("nothing is opened"));
        assert!(text.starts_with("open exited with "), "{text}");
    }
}
