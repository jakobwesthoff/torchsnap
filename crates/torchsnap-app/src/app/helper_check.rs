// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hidden `--check-helpers` mode.
//!
//! `tools/verify-bundle --check-helpers` runs the app in this mode, for
//! `just bundle`, `just bundle-smoke`, the signing recipes, the release
//! build and the update rehearsal. It starts the compile helper as a
//! gadget's compile does and maps and runs what the helper compiled, in a
//! temporary directory. A helper that is missing, does not start, was
//! built with another engine configuration, or whose output this process
//! may not run fails the mode. It runs before anything else of the start and
//! never opens a window.

use anyhow::Context as _;
use torchsnap_gadget_runtime::runtime::{Compiler, WasmRuntime, check_compiler};

const FLAG: &str = "--check-helpers";

/// Exit code when other arguments follow the flag.
const USAGE_EXIT: i32 = 2;

/// Runs the mode when the process arguments ask for it. Returns the exit
/// code, or `None` for a normal start.
pub fn run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with(&args, Compiler::bundled)
}

/// [`run`] with the arguments and the compiler given, for tests.
pub fn run_with(args: &[String], compiler: impl FnOnce() -> Compiler) -> Option<i32> {
    if args.first().map(String::as_str) != Some(FLAG) {
        return None;
    }
    if args.len() != 1 {
        say(
            &mut std::io::stderr(),
            format_args!("usage: torchsnap {FLAG}"),
        );
        return Some(USAGE_EXIT);
    }
    match check(compiler()) {
        Ok(()) => {
            say(&mut std::io::stdout(), format_args!("the helpers work"));
            Some(0)
        }
        Err(error) => {
            say(
                &mut std::io::stderr(),
                format_args!("a helper does not work: {error:#}"),
            );
            Some(1)
        }
    }
}

/// Writes a line for the script that runs this mode. The logger does not
/// exist yet at this point of the start, so the line goes to the stream
/// directly. A closed pipe loses the line, not the exit code.
fn say(out: &mut impl std::io::Write, line: std::fmt::Arguments<'_>) {
    torchsnap_base::best_effort::discard(
        writeln!(out, "{line}"),
        "a failed write has nowhere left to be reported",
    );
}

fn check(compiler: Compiler) -> anyhow::Result<()> {
    let runtime = WasmRuntime::new(compiler).context("create the WASM runtime")?;
    let dir = tempfile::tempdir().context("create a temporary directory")?;
    check_compiler(&runtime, dir.path()).context("check the compile helper")
}

#[cfg(test)]
#[path = "helper_check_tests.rs"]
mod tests;
