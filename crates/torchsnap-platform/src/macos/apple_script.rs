// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AppleScript through the `osascript` command-line tool.

use std::process::Command;

/// The program that runs AppleScript. The absolute path keeps a `PATH` of
/// the user's shell from choosing which `osascript` runs.
const OSASCRIPT: &str = "/usr/bin/osascript";

/// `osascript -e <script>`, for [`crate::unix::system_tool::run`].
pub(crate) fn apple_script(script: &str) -> Command {
    let mut command = Command::new(OSASCRIPT);
    command.arg("-e").arg(script);
    command
}

#[cfg(test)]
#[path = "apple_script_tests.rs"]
mod tests;
