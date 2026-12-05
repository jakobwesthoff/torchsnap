// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// macOS System Commands Factory
//
// Assembles the full set of system commands available on macOS.
// =========================================================

mod appearance;
mod power;
mod utilities;

use std::process::Command;

use anyhow::Context;

use super::SystemCommand;

/// Run a system tool to completion and fail on a non-zero exit, with the
/// tool's stderr in the error, so `execute` does not dismiss the
/// launcher as if the command worked. `description` names the action
/// for the error context.
fn run_tool(command: &mut Command, description: &str) -> anyhow::Result<()> {
    let output = command.output().with_context(|| description.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "{description} failed ({}): {}",
            output.status,
            stderr.trim()
        );
    }
    Ok(())
}

pub fn system_commands() -> Vec<Box<dyn SystemCommand>> {
    vec![
        Box::new(power::LockScreen),
        Box::new(power::Sleep),
        Box::new(power::Restart),
        Box::new(power::Shutdown),
        Box::new(power::LogOut),
        Box::new(appearance::ToggleAppearance),
        Box::new(utilities::EmptyTrash),
        Box::new(utilities::StartScreenSaver),
        Box::new(utilities::EjectDisc),
    ]
}

#[cfg(test)]
mod tests;
