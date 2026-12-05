// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scripts that drive other applications, for the system commands.

/// Runs scripts of the platform's scripting language. The embedding
/// application implements it over the operating system.
pub trait ScriptRunner: Send + Sync {
    /// Runs an AppleScript expression to its end and fails with what the
    /// script runner said when the script fails.
    fn run_script(&self, script: &str) -> anyhow::Result<()>;
}
