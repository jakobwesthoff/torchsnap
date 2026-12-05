// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hidden `--verify-update <archive> <sig> <version>` mode.
//!
//! `release-build` runs the release binary in this mode on the archive it
//! is about to publish. It is the same check, with the same compiled-in
//! key, that an installed app applies to the download, so a release that
//! passes is one the new client accepts. The mode runs before any other
//! start step and never opens a window.

use std::path::Path;

use anyhow::Context as _;
use torchsnap_core::updates::engine::RELEASE_PUBLIC_KEY;
use torchsnap_core::updates::{extract, verify};

const FLAG: &str = "--verify-update";

/// Exit code when the arguments are not `<archive> <sig> <version>`.
const USAGE_EXIT: i32 = 2;

/// Runs the mode when the process arguments ask for it. Returns the exit
/// code, or `None` for a normal start.
pub fn run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with(&args, RELEASE_PUBLIC_KEY)
}

/// [`run`] with the arguments and the key given, for tests.
pub fn run_with(args: &[String], public_key: &str) -> Option<i32> {
    if args.first().map(String::as_str) != Some(FLAG) {
        return None;
    }
    let [_, archive, signature, version] = args else {
        say(
            &mut std::io::stderr(),
            format_args!("usage: torchsnap {FLAG} <archive> <signature file> <version>"),
        );
        return Some(USAGE_EXIT);
    };
    match check(
        Path::new(archive),
        Path::new(signature),
        version,
        public_key,
    ) {
        Ok(()) => {
            say(
                &mut std::io::stdout(),
                format_args!("{archive} is a valid update to {version}"),
            );
            Some(0)
        }
        Err(error) => {
            say(
                &mut std::io::stderr(),
                format_args!("{archive} is not a valid update to {version}: {error:#}"),
            );
            Some(1)
        }
    }
}

/// Writes a line for the release script that runs this mode. The logger
/// does not exist yet at this point of the start, so the line goes to the
/// stream directly. A closed pipe loses the line, not the exit code.
fn say(out: &mut impl std::io::Write, line: std::fmt::Arguments<'_>) {
    torchsnap_core::best_effort::discard(
        writeln!(out, "{line}"),
        "a failed write has nowhere left to be reported",
    );
}

/// What an installed app checks of a download before it touches the
/// installed bundle: the signature, the signed version and the archive's
/// layout, including the version in its `Info.plist`.
fn check(archive: &Path, signature: &Path, version: &str, public_key: &str) -> anyhow::Result<()> {
    let archive = std::fs::read(archive).context("read the archive")?;
    let signature = std::fs::read_to_string(signature).context("read the signature file")?;
    verify::verify_archive(&archive, &signature, public_key, version)
        .context("verify the signature")?;
    let staging = tempfile::tempdir().context("create a staging directory")?;
    extract::extract(&archive, staging.path(), version).context("extract the archive")?;
    Ok(())
}

#[cfg(test)]
#[path = "verify_mode_tests.rs"]
mod tests;
