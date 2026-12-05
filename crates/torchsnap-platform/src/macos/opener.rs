// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and files and revealing them in Finder through `open(1)`,
//! which reports a failure as its exit status.

use std::path::Path;
use std::process::Command;

use anyhow::Context as _;

use crate::{Opener, PlatformError, PlatformResult};

pub struct MacOpener;

fn run_open(operation: &'static str, args: &[&str]) -> PlatformResult<()> {
    debug_assert!(
        !crate::is_main_thread(),
        "{operation} blocks on open(1); call it off the main thread"
    );
    open_with("open", args).map_err(|source| PlatformError::failed(operation, source))
}

#[expect(
    clippy::disallowed_methods,
    reason = "open(1) reports a failure only through its exit status; callers run off the main thread"
)]
fn open_with(program: &str, args: &[&str]) -> anyhow::Result<()> {
    // A gadget receives this context as the start of its error, so it
    // keeps the sentence the gadget has always seen.
    let status = Command::new(program)
        .args(args)
        .status()
        .context("could not start open")?;
    anyhow::ensure!(status.success(), "open exited with {status}");
    Ok(())
}

impl Opener for MacOpener {
    fn open_url(&self, url: &str) -> PlatformResult<()> {
        run_open("Opener::open_url", &[url])
    }

    fn open_path(&self, path: &Path) -> PlatformResult<()> {
        run_open("Opener::open_path", &[&path.to_string_lossy()])
    }

    fn reveal_path(&self, path: &Path) -> PlatformResult<()> {
        run_open("Opener::reveal_path", &["-R", &path.to_string_lossy()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_open_program_is_reported_as_could_not_start_open() {
        let error = open_with("torchsnap-no-such-program", &[]).expect_err("no such program");

        assert_eq!(
            format!("{error:#}"),
            "could not start open: No such file or directory (os error 2)"
        );
    }
}
