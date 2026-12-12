// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AppleScript through the `osascript` command-line tool.

use std::process::Command;

use crate::{PlatformError, PlatformResult, Scripts};

/// The program that runs AppleScript. The absolute path keeps a `PATH` of
/// the user's shell from choosing which `osascript` runs.
const OSASCRIPT: &str = "/usr/bin/osascript";

/// `osascript -e <script>`, for [`crate::unix::system_tool::run`].
pub(crate) fn apple_script(script: &str) -> Command {
    let mut command = Command::new(OSASCRIPT);
    command.arg("-e").arg(script);
    command
}

pub struct MacScripts;

impl Scripts for MacScripts {
    #[expect(
        clippy::disallowed_methods,
        reason = "the call blocks until the script ends, which the trait's caller expects"
    )]
    fn run_apple_script(&self, script: &str) -> PlatformResult<String> {
        const OPERATION: &str = "Scripts::run_apple_script";
        let output = Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .output()
            .map_err(|source| PlatformError::failed(OPERATION, source))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(PlatformError::failed(
                OPERATION,
                format!("osascript failed: {}", stderr.trim()),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

#[cfg(test)]
#[path = "scripts_tests.rs"]
mod tests;
