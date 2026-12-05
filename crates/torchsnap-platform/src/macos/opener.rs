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
    open(args).map_err(|source| PlatformError::failed(operation, source))
}

#[expect(
    clippy::disallowed_methods,
    reason = "open(1) reports a failure only through its exit status; callers run off the main thread"
)]
fn open(args: &[&str]) -> anyhow::Result<()> {
    let status = Command::new("open")
        .args(args)
        .status()
        .context("start open")?;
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
