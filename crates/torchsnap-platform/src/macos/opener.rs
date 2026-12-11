// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and files and revealing them in Finder through `open(1)`,
//! which reports a failure as its exit status. The `open` crate builds
//! the command that opens; [`run_until_one_succeeds`] runs it and ends it
//! at the limit, which only stops the wait for LaunchServices.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use crate::unix::open_runner::{AtLimit, run_until_one_succeeds};
use crate::{OpenLimit, Opener, PlatformError, PlatformResult};

pub struct MacOpener;

/// The program that opens things. The absolute path keeps a `PATH` of the
/// user's shell from choosing which `open` runs.
const OPEN_PROGRAM: &str = "/usr/bin/open";

/// Runs `commands` for `operation` and turns a failure into its error.
pub(crate) fn run_open(
    operation: &'static str,
    commands: Vec<Command>,
    limit: &OpenLimit,
) -> PlatformResult<()> {
    debug_assert!(
        !crate::macos::is_main_thread(),
        "{operation} blocks on open(1); call it off the main thread"
    );
    run_until_one_succeeds(commands, limit, AtLimit::Stop)
        .map_err(|source| PlatformError::failed(operation, source))
}

/// `open -- <target>`: the `open` crate's one command on macOS, which
/// ends the options of `open(1)` before the target. A URL or path a
/// gadget chose may start with `-`, and without that marker `open` reads
/// it as an option such as `-a` or `-b`, which names the application to
/// launch.
pub(crate) fn open_commands(target: impl AsRef<OsStr>) -> Vec<Command> {
    open::commands(target)
}

/// `open -R -- <path>`, which selects `path` in Finder. The `open` crate
/// has no reveal.
fn reveal_command(path: &Path) -> Command {
    let mut command = Command::new(OPEN_PROGRAM);
    command.args(["-R", "--"]).arg(path);
    command
}

impl Opener for MacOpener {
    fn open_url(&self, url: &str, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("Opener::open_url", open_commands(url), limit)
    }

    fn open_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("Opener::open_path", open_commands(path), limit)
    }

    fn reveal_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("Opener::reveal_path", vec![reveal_command(path)], limit)
    }
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
