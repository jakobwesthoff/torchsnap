// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the desktop session offers this process, read once at start.
//! [`super::build`] chooses every Linux service from it.

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

/// What the desktop session offers this process. The only Linux code that
/// reads the desktop session's environment. A field is a fact or a usable
/// handle, never "feature X is on", and exists only where a service's
/// `from_session` reads it. The default is a session that offers nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinuxSession {
    /// The display server GPUI connected to.
    pub display: DisplayServer,
    /// The desktops the session names in `XDG_CURRENT_DESKTOP`, in its
    /// order, such as `["ubuntu", "GNOME"]`. The `OnlyShowIn` and
    /// `NotShowIn` keys of a `.desktop` file are matched against them.
    pub desktops: Vec<String>,
    /// The `gio` program on `PATH`, which starts a `.desktop` file the way
    /// GNOME's shell does.
    pub gio: Option<PathBuf>,
    /// The `systemd-run` program on `PATH`, when the user's service manager
    /// runs, so an app can be started in a scope of its own.
    pub systemd_run: Option<PathBuf>,
    /// The address of the session's D-Bus, as `zbus` connects to it.
    pub session_bus: Option<String>,
}

/// The display server a process draws its windows on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayServer {
    Wayland,
    X11,
    /// No display server: GPUI runs headless.
    #[default]
    None,
}

impl LinuxSession {
    /// The session of this process. `display` is GPUI's own choice, so the
    /// session never repeats GPUI's rule for picking a display server.
    pub fn from_environment(display: DisplayServer) -> Self {
        Self::from_variables(display, |name| std::env::var_os(name))
    }

    /// The session `variable` describes, which answers an environment
    /// variable's value by its name. Tests hand in a made-up environment.
    fn from_variables(display: DisplayServer, variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let search_path = variable("PATH").unwrap_or_default();
        let runtime_dir = variable("XDG_RUNTIME_DIR").map(PathBuf::from);
        Self {
            display,
            desktops: variable("XDG_CURRENT_DESKTOP")
                .map(|desktops| {
                    desktops
                        .to_string_lossy()
                        .split(':')
                        .filter(|desktop| !desktop.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            gio: find_program(&search_path, "gio"),
            systemd_run: runtime_dir
                .as_deref()
                .filter(|runtime_dir| user_manager_runs(runtime_dir))
                .and_then(|_| find_program(&search_path, "systemd-run")),
            session_bus: session_bus_address(
                variable("DBUS_SESSION_BUS_ADDRESS"),
                runtime_dir.as_deref(),
            ),
        }
    }
}

/// Whether the user's systemd instance runs: it listens on `private` in
/// its folder below the runtime folder for as long as it runs. Reading a
/// file is cheaper at start than asking `systemctl --user`.
fn user_manager_runs(runtime_dir: &Path) -> bool {
    runtime_dir.join("systemd/private").exists()
}

/// The session bus's address: the one the session names, else the bus
/// socket systemd keeps in the runtime folder, where the D-Bus
/// specification lets a client look when the session names none.
fn session_bus_address(named: Option<OsString>, runtime_dir: Option<&Path>) -> Option<String> {
    named
        .map(|address| address.to_string_lossy().into_owned())
        .filter(|address| !address.is_empty())
        .or_else(|| {
            let socket = runtime_dir?.join("bus");
            socket
                .exists()
                .then(|| format!("unix:path={}", socket.display()))
        })
}

/// The first executable file named `name` in the folders of `search_path`,
/// the way a shell finds a command.
fn find_program(search_path: &std::ffi::OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(search_path)
        .map(|folder| folder.join(name))
        .find(|candidate| {
            candidate.metadata().is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
