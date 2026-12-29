// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs the command-line tools behind the system actions: the session,
//! dark mode, the trash, the screen saver and the disc drive. Each
//! service builds its command in a function its tests can read, and
//! [`run`] runs it to its end.

use std::path::Path;
use std::process::Command;

use crate::{PlatformError, PlatformResult};

/// Runs `command` to its end for `operation` and returns what it printed,
/// trimmed. A tool that cannot start, or that exits with a failure, fails
/// with its stderr in the error, so the caller does not report an action
/// as done that did not happen. The error names the tool without its
/// folder, as the launcher shows it on one line.
#[expect(
    clippy::disallowed_methods,
    reason = "the system action traits block until the system took the request on"
)]
pub(crate) fn run(operation: &'static str, mut command: Command) -> PlatformResult<String> {
    let program = Path::new(command.get_program())
        .file_name()
        .unwrap_or(command.get_program())
        .to_string_lossy()
        .into_owned();
    let output = command.output().map_err(|source| {
        PlatformError::failed(
            operation,
            anyhow::Error::new(source).context(format!("could not start {program}")),
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut failure = format!("{program} failed ({})", output.status);
        if !stderr.trim().is_empty() {
            failure = format!("{failure}: {}", stderr.trim());
        }
        return Err(PlatformError::failed(operation, failure));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The program and the arguments of `command`, for tests that pin what a
/// service runs.
#[cfg(test)]
pub(crate) fn program_and_arguments(command: &Command) -> (String, Vec<String>) {
    (
        command.get_program().to_string_lossy().into_owned(),
        command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect(),
    )
}

#[cfg(test)]
#[path = "system_tool_tests.rs"]
mod tests;
