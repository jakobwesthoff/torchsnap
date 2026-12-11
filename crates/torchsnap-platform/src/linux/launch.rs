// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting an app from its `.desktop` file with `gio launch`, which runs
//! the file's `Exec=` line. `xdg-open` would show the file in the text
//! editor instead.
//!
//! The app must outlive Torchsnap:
//!
//! - With a user service manager, `systemd-run --user --scope` gives the
//!   app a scope of its own. Without one the app lands in Torchsnap's
//!   cgroup, and stopping Torchsnap as a systemd service kills it.
//! - Without systemd nobody ends a whole cgroup, so only the process
//!   group matters: every launch starts in a session of its own
//!   (`setsid`), which also leaves Torchsnap's process group.
//!
//! The app gets Torchsnap's environment without its own `TORCHSNAP_`
//! variables: a Torchsnap started from a test instance would otherwise
//! use the instance's throw-away profile.

use std::ffi::OsString;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::LinuxSession;
use crate::unix::open_runner::{AtLimit, run_until_one_succeeds};
use crate::{AppLauncher, OpenLimit, PlatformError, PlatformResult};

pub struct GioLaunch {
    gio: PathBuf,
    /// `systemd-run`, when the session found it and a running user manager.
    scope: Option<PathBuf>,
    /// The variables the launched app does not get.
    own_variables: Vec<OsString>,
}

impl GioLaunch {
    /// The launcher of `session`, or `None` without `gio` on `PATH`.
    pub fn from_session(session: &LinuxSession) -> Option<Self> {
        Some(Self {
            gio: session.gio.clone()?,
            scope: session.systemd_run.clone(),
            own_variables: session.own_variables.clone(),
        })
    }

    /// `[systemd-run --user --scope --collect --] gio launch <file>`, in a
    /// session of its own and without Torchsnap's own variables.
    /// `--collect` removes the scope once the app ended, also after a
    /// failure, so failed scopes do not pile up in the user manager.
    fn command(&self, desktop_file: &Path) -> Command {
        let mut command = match &self.scope {
            Some(systemd_run) => {
                let mut command = Command::new(systemd_run);
                command
                    .args(["--user", "--scope", "--collect", "--"])
                    .arg(&self.gio);
                command
            }
            None => Command::new(&self.gio),
        };
        command.arg("launch").arg(desktop_file);
        for name in &self.own_variables {
            command.env_remove(name);
        }
        // SAFETY: `setsid` is async-signal-safe and touches no memory of the
        // parent, as the code between `fork` and `exec` must.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        command
    }
}

impl AppLauncher for GioLaunch {
    /// Returns once `gio` started the app's process. At the limit it
    /// stops waiting and leaves `gio` running, since `gio` may still be
    /// starting the app.
    fn launch(&self, app: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        run_until_one_succeeds(vec![self.command(app)], limit, AtLimit::LetRun)
            .map_err(|source| PlatformError::failed("AppLauncher::launch", source))
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
