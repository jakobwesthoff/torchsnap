// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Launch at login through a LaunchAgent plist, in the file and format that
//! releases up to 0.16 wrote with `auto-launch` in LaunchAgent mode:
//! `~/Library/LaunchAgents/Torchsnap.plist`, labelled `Torchsnap`, running
//! the bundle's executable. Existing users therefore read as enabled, and
//! this build can turn the item off.
//!
//! `auto-launch` always writes below the real home directory, so it cannot
//! target a temporary directory. This module writes the same plist itself
//! and takes the directory as a parameter, which keeps every test away
//! from the user's real login items.

use std::path::{Path, PathBuf};

use anyhow::Context as _;

use crate::{LoginItem, PlatformError, PlatformResult};

/// Releases up to 0.16 named the agent after the product, and the file after
/// the agent. Changing it orphans the plist of every existing install.
const AGENT_LABEL: &str = "Torchsnap";

pub struct MacLoginItem {
    agents_dir: Option<PathBuf>,
    executable: Option<PathBuf>,
}

impl MacLoginItem {
    pub fn new(agents_dir: PathBuf, executable: PathBuf) -> Self {
        Self {
            agents_dir: Some(agents_dir),
            executable: Some(executable),
        }
    }

    /// The running binary, registered in the user's LaunchAgents. A
    /// location that cannot be resolved is reported by the calls that
    /// need it, so building the platform never fails.
    pub fn for_current_process() -> Self {
        Self {
            agents_dir: std::env::home_dir().map(|home| home.join("Library/LaunchAgents")),
            executable: std::env::current_exe()
                .and_then(|exe| exe.canonicalize())
                .ok(),
        }
    }

    fn plist_path(&self, operation: &'static str) -> PlatformResult<PathBuf> {
        let dir = self
            .agents_dir
            .as_deref()
            .ok_or_else(|| PlatformError::failed(operation, "the home directory is unknown"))?;
        Ok(dir.join(format!("{AGENT_LABEL}.plist")))
    }
}

/// The plist `auto-launch` generates in LaunchAgent mode for an app with
/// no arguments and no associated bundle identifiers, which is what releases
/// up to 0.16 registered.
fn launch_agent_plist(executable: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n  \
<dict>\n  \
    <key>Label</key>\n  \
    <string>{AGENT_LABEL}</string>\n  \
    <key>AssociatedBundleIdentifiers</key>\n  \
    <array></array>\n  \
    <key>ProgramArguments</key>\n  \
    <array><string>{}</string></array>\n  \
    <key>RunAtLoad</key>\n  \
    <true/>\n  \
    </dict>\n\
</plist>",
        escape_xml(executable)
    )
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl LoginItem for MacLoginItem {
    /// Enabled means the plist exists, as it did in releases up to 0.16, so a
    /// file written by one of them counts whatever executable it names.
    fn is_enabled(&self) -> PlatformResult<bool> {
        Ok(self.plist_path("LoginItem::is_enabled")?.exists())
    }

    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        const OPERATION: &str = "LoginItem::set_enabled";
        let plist = self.plist_path(OPERATION)?;
        let changed = if enabled {
            self.write_plist(&plist)
        } else {
            remove_plist(&plist)
        };
        changed.map_err(|source| PlatformError::failed(OPERATION, source))
    }
}

impl MacLoginItem {
    fn write_plist(&self, plist: &Path) -> anyhow::Result<()> {
        let executable = self
            .executable
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("the executable path is unknown"))?;
        anyhow::ensure!(
            executable.is_absolute(),
            "{} is not an absolute path",
            executable.display()
        );
        // Settings shows these contexts as the start of its line, so they
        // read as sentences ("could not write ...") and not as steps.
        let agents_dir = plist.parent().expect("the plist path has a directory");
        std::fs::create_dir_all(agents_dir)
            .with_context(|| format!("could not create {}", agents_dir.display()))?;
        std::fs::write(plist, launch_agent_plist(&executable.to_string_lossy()))
            .with_context(|| format!("could not write {}", plist.display()))
    }
}

/// A plist that is already gone counts as removed.
fn remove_plist(plist: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(plist) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("could not remove {}", plist.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "login_item_tests.rs"]
mod tests;
