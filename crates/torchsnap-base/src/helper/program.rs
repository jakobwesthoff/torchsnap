// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which executable a helper runs as, with which arguments and which
//! environment.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::Helper;

/// The executable of a helper and what it is started with. The
/// supervisor clears the environment, so `env` is all the helper sees.
#[derive(Clone, Debug)]
pub struct Program {
    pub(crate) path: PathBuf,
    pub(crate) args: Vec<OsString>,
    pub(crate) env: Vec<(OsString, OsString)>,
}

/// The file name of the helper of kind `H`: `torchsnap-helper-<NAME>`.
pub fn executable_name<H: Helper>() -> String {
    format!(
        "torchsnap-helper-{}{}",
        H::NAME,
        std::env::consts::EXE_SUFFIX
    )
}

impl Program {
    /// The executable at `path`, without arguments or environment.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            args: Vec::new(),
            env: Vec::new(),
        }
    }

    /// The helper of kind `H` that ships with this binary: next to it, as
    /// in `Contents/MacOS/` of the bundle, in `bin/` of a Linux install
    /// (ADR 149) and in `target/<profile>/` of a build. `None` when it is
    /// not there.
    ///
    /// The path comes from `current_exe()` alone, never from `PATH` or an
    /// environment variable, so nothing outside the installation chooses
    /// the code the app starts.
    pub fn bundled<H: Helper>() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        locate(&exe, &executable_name::<H>()).map(Self::at)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// This test binary, run with only `entry_test` (its full path, such as
    /// `helper::supervisor::tests::echo_entry`), whose body calls
    /// [`serve_test_entry`](super::serve_test_entry). `env` is passed to
    /// the helper, and so is `LLVM_PROFILE_FILE` when it is set, so a
    /// coverage run counts the helper's side.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_binary(entry_test: &str, env: &[(&str, &str)]) -> Self {
        let mut program = Self::at(std::env::current_exe().expect("a test knows its own binary"));
        // `--nocapture` lets the helper's stderr through to the
        // supervisor, which libtest would otherwise keep.
        program.args = [entry_test, "--exact", "--nocapture", "--test-threads=1"]
            .into_iter()
            .map(OsString::from)
            .collect();
        program.env.push((
            OsString::from(super::serve::TEST_ENTRY_VARIABLE),
            OsString::from("1"),
        ));
        program.env.extend(
            env.iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value))),
        );
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            program
                .env
                .push((OsString::from("LLVM_PROFILE_FILE"), profile));
        }
        program
    }
}

/// The file `file_name` next to the executable `exe`, or one directory up
/// when `exe` is an example in `target/<profile>/examples/`, since cargo
/// builds the helpers into `target/<profile>/`.
fn locate(exe: &Path, file_name: &str) -> Option<PathBuf> {
    let mut dir = exe.parent()?;
    if dir.file_name().is_some_and(|name| name == "examples") {
        dir = dir.parent()?;
    }
    let candidate = dir.join(file_name);
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
#[path = "program_tests.rs"]
mod tests;
