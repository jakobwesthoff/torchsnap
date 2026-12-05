// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and files and revealing them in Finder through `open(1)`,
//! which reports a failure as its exit status.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::Context as _;

use crate::{Opener, PlatformError, PlatformResult};

pub struct MacOpener;

/// The program that opens things. The absolute path keeps a `PATH` of the
/// user's shell from choosing which `open` runs.
const OPEN_PROGRAM: &str = "/usr/bin/open";

/// Ends the options of `open(1)`. A URL or path a gadget chose may start
/// with `-`, and without this marker `open` reads it as an option such as
/// `-a` or `-b`, which names the application to launch.
const END_OF_OPTIONS: &str = "--";

fn run_open(
    operation: &'static str,
    open: impl FnOnce(&str) -> anyhow::Result<()>,
) -> PlatformResult<()> {
    debug_assert!(
        !crate::macos::is_main_thread(),
        "{operation} blocks on open(1); call it off the main thread"
    );
    open(OPEN_PROGRAM).map_err(|source| PlatformError::failed(operation, source))
}

#[expect(
    clippy::disallowed_methods,
    reason = "open(1) reports a failure only through its exit status; callers run off the main thread"
)]
fn open_with(program: &str, args: &[&OsStr]) -> anyhow::Result<()> {
    // A gadget receives this context as the start of its error, so it
    // keeps the sentence the gadget has always seen.
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .context("could not start open")?;
    anyhow::ensure!(status.success(), "open exited with {status}");
    Ok(())
}

fn open_url_via(program: &str, url: &str) -> anyhow::Result<()> {
    open_with(program, &[OsStr::new(END_OF_OPTIONS), OsStr::new(url)])
}

fn open_path_via(program: &str, path: &Path) -> anyhow::Result<()> {
    open_with(program, &[OsStr::new(END_OF_OPTIONS), path.as_os_str()])
}

fn reveal_path_via(program: &str, path: &Path) -> anyhow::Result<()> {
    open_with(
        program,
        &[
            OsStr::new("-R"),
            OsStr::new(END_OF_OPTIONS),
            path.as_os_str(),
        ],
    )
}

impl Opener for MacOpener {
    fn open_url(&self, url: &str) -> PlatformResult<()> {
        run_open("Opener::open_url", |program| open_url_via(program, url))
    }

    fn open_path(&self, path: &Path) -> PlatformResult<()> {
        run_open("Opener::open_path", |program| open_path_via(program, path))
    }

    fn reveal_path(&self, path: &Path) -> PlatformResult<()> {
        run_open("Opener::reveal_path", |program| {
            reveal_path_via(program, path)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    /// A program that records what `open(1)` would have received: one
    /// argument per line in `<script>.args`, and `<script>.stdin` holding
    /// `null` when its standard input is `/dev/null`.
    struct Recorder {
        dir: tempfile::TempDir,
    }

    impl Recorder {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("a temp dir");
            let script = dir.path().join("open");
            std::fs::write(
                &script,
                "#!/bin/sh\n\
                 for argument in \"$@\"; do printf '%s\\n' \"$argument\"; done > \"$0.args\"\n\
                 if [ /dev/stdin -ef /dev/null ]; then echo null; else echo inherited; fi > \"$0.stdin\"\n",
            )
            .expect("the script is written");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("the script is executable");
            Self { dir }
        }

        fn program(&self) -> String {
            self.dir
                .path()
                .join("open")
                .to_str()
                .expect("utf-8 path")
                .to_owned()
        }

        fn arguments(&self) -> Vec<Vec<u8>> {
            let bytes = std::fs::read(self.dir.path().join("open.args")).expect("the script ran");
            bytes
                .strip_suffix(b"\n")
                .expect("every argument ends in a newline")
                .split(|byte| *byte == b'\n')
                .map(<[u8]>::to_vec)
                .collect()
        }

        fn stdin(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("open.stdin"))
                .expect("the script ran")
                .trim()
                .to_owned()
        }
    }

    #[test]
    fn a_missing_open_program_is_reported_as_could_not_start_open() {
        let error = open_with("torchsnap-no-such-program", &[]).expect_err("no such program");

        assert_eq!(
            format!("{error:#}"),
            "could not start open: No such file or directory (os error 2)"
        );
    }

    #[test]
    fn the_open_program_is_the_system_tool_by_absolute_path() {
        assert_eq!(OPEN_PROGRAM, "/usr/bin/open");
    }

    #[test]
    fn a_url_that_looks_like_an_option_follows_the_end_of_options_marker() {
        let recorder = Recorder::new();

        open_url_via(&recorder.program(), "-aTerminal").expect("the stub succeeds");

        assert_eq!(
            recorder.arguments(),
            [b"--".to_vec(), b"-aTerminal".to_vec()]
        );
    }

    #[test]
    fn a_path_that_looks_like_an_option_follows_the_end_of_options_marker() {
        let recorder = Recorder::new();

        open_path_via(&recorder.program(), Path::new("-bcom.apple.Terminal"))
            .expect("the stub succeeds");

        assert_eq!(
            recorder.arguments(),
            [b"--".to_vec(), b"-bcom.apple.Terminal".to_vec()]
        );
    }

    #[test]
    fn revealing_a_path_keeps_its_option_before_the_end_of_options_marker() {
        let recorder = Recorder::new();

        reveal_path_via(&recorder.program(), Path::new("-bcom.apple.Terminal"))
            .expect("the stub succeeds");

        assert_eq!(
            recorder.arguments(),
            [
                b"-R".to_vec(),
                b"--".to_vec(),
                b"-bcom.apple.Terminal".to_vec()
            ]
        );
    }

    #[test]
    fn a_path_that_is_no_utf8_text_reaches_the_program_byte_for_byte() {
        let recorder = Recorder::new();
        let path = Path::new(OsStr::from_bytes(b"/tmp/caf\xe9-\xff"));

        open_path_via(&recorder.program(), path).expect("the stub succeeds");

        assert_eq!(
            recorder.arguments(),
            [b"--".to_vec(), b"/tmp/caf\xe9-\xff".to_vec()]
        );
    }

    // Red only where the test runner's own standard input is not
    // `/dev/null`; run it with `< Cargo.toml` to see it fail.
    #[test]
    fn the_program_reads_no_standard_input() {
        let recorder = Recorder::new();

        open_url_via(&recorder.program(), "https://example.org").expect("the stub succeeds");

        assert_eq!(recorder.stdin(), "null");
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
            MacOpener.open_path(missing),
            MacOpener.reveal_path(missing),
            MacOpener.open_url("-aTorchsnapNoSuchApplication"),
        ] {
            let text = failure_text(error.expect_err("nothing is opened"));
            assert!(text.starts_with("open exited with "), "{text}");
        }
    }
}
