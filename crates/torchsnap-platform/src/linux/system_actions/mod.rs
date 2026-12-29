// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The system actions: the session, dark mode, the trash, the screen saver
//! and the disc drive. The way of these services is a split
//! (`docs/development.md`, "Linux desktops"), per command: each file here
//! is one mechanism, with a `from_session` and the [`Call`]s it makes, and
//! `super::build` picks the first that exists for each command.
//! [`LinuxSystemActions`] makes the picked calls.

pub(super) mod desktop_screen_saver;
pub(super) mod eject;
pub(super) mod gio_trash;
pub(super) mod gnome_color_scheme;
pub(super) mod gnome_session;
pub(super) mod ktrash;
pub(super) mod logind;
mod plasma;
pub(super) mod plasma_dark_mode;
pub(super) mod plasma_screen_saver;
pub(super) mod plasma_shutdown;
pub(super) mod xfce_session;
pub(super) mod xflock;

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context as _;
use ashpd::zbus;

use crate::unix::system_tool::run;
use crate::{
    DarkMode, DiscDrive, Features, PlatformError, PlatformResult, ScreenSaver, Trash, UserSession,
};

/// What one command does on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Call {
    /// A command line tool that is run to its end.
    Tool {
        program: PathBuf,
        arguments: Vec<String>,
    },
    /// A method call on one of the two D-Bus buses.
    Bus(BusCall),
    /// Looking for the optical drive and ejecting its disc.
    Eject(eject::Eject),
}

impl Call {
    fn run(&self, operation: &'static str, session_bus: Option<&str>) -> PlatformResult<()> {
        match self {
            Self::Tool { program, arguments } => {
                let mut command = Command::new(program);
                command.args(arguments);
                run(operation, command).map(drop)
            }
            Self::Bus(call) => async_io::block_on(call.send(session_bus))
                .map_err(|source| PlatformError::failed(operation, source)),
            Self::Eject(eject) => eject.run(operation, Path::new("/sys/class/block")),
        }
    }
}

/// How this desktop reads and sets its dark mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DarkModeWay {
    Gnome(gnome_color_scheme::GnomeColorScheme),
    Plasma(plasma_dark_mode::PlasmaDarkMode),
}

// =========================================================
// D-Bus calls
// =========================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bus {
    Session,
    System,
}

/// The arguments the methods of the system actions take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arguments {
    None,
    Number(u32),
    Flag(bool),
    Flags(bool, bool),
    Text(&'static str),
}

/// One method call, with the names D-Bus addresses it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BusCall {
    pub(super) bus: Bus,
    pub(super) destination: &'static str,
    pub(super) path: &'static str,
    pub(super) interface: &'static str,
    pub(super) method: &'static str,
    pub(super) arguments: Arguments,
}

impl BusCall {
    /// Waits for the reply, which a desktop may hold back while it shows a
    /// dialog of its own.
    async fn send(&self, session_bus: Option<&str>) -> anyhow::Result<()> {
        let builder = match self.bus {
            Bus::Session => {
                zbus::connection::Builder::address(session_bus.context("the session has no bus")?)
            }
            Bus::System => zbus::connection::Builder::system(),
        };
        let connection = builder
            .context("read the bus address")?
            .build()
            .await
            .context("connect to the bus")?;

        let destination = Some(self.destination);
        let interface = Some(self.interface);
        let (path, method) = (self.path, self.method);
        let reply = match self.arguments {
            Arguments::None => {
                connection
                    .call_method(destination, path, interface, method, &())
                    .await
            }
            Arguments::Number(number) => {
                connection
                    .call_method(destination, path, interface, method, &(number,))
                    .await
            }
            Arguments::Flag(flag) => {
                connection
                    .call_method(destination, path, interface, method, &(flag,))
                    .await
            }
            Arguments::Flags(first, second) => {
                connection
                    .call_method(destination, path, interface, method, &(first, second))
                    .await
            }
            Arguments::Text(text) => {
                connection
                    .call_method(destination, path, interface, method, &(text,))
                    .await
            }
        };
        reply
            .map(drop)
            .or_else(cancelled_is_done)
            .with_context(|| format!("call {}.{}", self.interface, self.method))
    }
}

/// The D-Bus name of GLib's "Operation was cancelled", which a GNOME
/// session manager answers when the user closes its dialog.
const CANCELLED: &str = "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code19";

/// A dialog the user cancelled is what the user wanted, not a failure.
fn cancelled_is_done(error: zbus::Error) -> Result<(), zbus::Error> {
    match error {
        zbus::Error::MethodError(ref name, _, _) if name.as_str() == CANCELLED => Ok(()),
        error => Err(error),
    }
}

// =========================================================
// The services
// =========================================================

/// The call of each command, `None` where this computer has no way for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SystemCalls {
    pub(super) lock_screen: Option<Call>,
    pub(super) sleep: Option<Call>,
    pub(super) restart: Option<Call>,
    pub(super) shut_down: Option<Call>,
    pub(super) log_out: Option<Call>,
    pub(super) dark_mode: Option<DarkModeWay>,
    pub(super) empty_trash: Option<Call>,
    pub(super) screen_saver: Option<Call>,
    pub(super) eject_disc: Option<Call>,
}

/// The calls that restart, shut down and log out, which come from one way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SessionEnd {
    pub(super) restart: Option<Call>,
    pub(super) shut_down: Option<Call>,
    pub(super) log_out: Option<Call>,
}

impl SystemCalls {
    /// Turns on the feature of each command that has a call.
    pub(super) fn turn_on(&self, features: &mut Features) {
        features.lock_screen = self.lock_screen.is_some();
        features.sleep = self.sleep.is_some();
        features.restart = self.restart.is_some();
        features.shut_down = self.shut_down.is_some();
        features.log_out = self.log_out.is_some();
        features.dark_mode = self.dark_mode.is_some();
        features.trash = self.empty_trash.is_some();
        features.screen_saver = self.screen_saver.is_some();
        features.disc_drive = self.eject_disc.is_some();
    }
}

/// The five services of the system actions.
pub(super) struct LinuxSystemActions {
    /// The session bus the calls on it go to.
    pub(super) session_bus: Option<String>,
    pub(super) calls: SystemCalls,
}

impl LinuxSystemActions {
    fn run(&self, call: &Option<Call>, operation: &'static str) -> PlatformResult<()> {
        call.as_ref()
            .ok_or(PlatformError::Unsupported { operation })?
            .run(operation, self.session_bus.as_deref())
    }
}

impl UserSession for LinuxSystemActions {
    fn lock_screen(&self) -> PlatformResult<()> {
        self.run(&self.calls.lock_screen, "UserSession::lock_screen")
    }

    fn sleep(&self) -> PlatformResult<()> {
        self.run(&self.calls.sleep, "UserSession::sleep")
    }

    fn restart(&self) -> PlatformResult<()> {
        self.run(&self.calls.restart, "UserSession::restart")
    }

    fn shut_down(&self) -> PlatformResult<()> {
        self.run(&self.calls.shut_down, "UserSession::shut_down")
    }

    fn log_out(&self) -> PlatformResult<()> {
        self.run(&self.calls.log_out, "UserSession::log_out")
    }
}

impl DarkMode for LinuxSystemActions {
    fn is_enabled(&self) -> PlatformResult<bool> {
        let operation = "DarkMode::is_enabled";
        match &self.calls.dark_mode {
            Some(DarkModeWay::Gnome(scheme)) => scheme.is_enabled(operation),
            Some(DarkModeWay::Plasma(themes)) => themes.is_enabled(operation),
            None => Err(PlatformError::Unsupported { operation }),
        }
    }

    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        let operation = "DarkMode::set_enabled";
        match &self.calls.dark_mode {
            Some(DarkModeWay::Gnome(scheme)) => scheme.set_enabled(operation, enabled),
            Some(DarkModeWay::Plasma(themes)) => themes.set_enabled(operation, enabled),
            None => Err(PlatformError::Unsupported { operation }),
        }
    }
}

impl Trash for LinuxSystemActions {
    fn empty(&self) -> PlatformResult<()> {
        self.run(&self.calls.empty_trash, "Trash::empty")
    }
}

impl ScreenSaver for LinuxSystemActions {
    fn start(&self) -> PlatformResult<()> {
        self.run(&self.calls.screen_saver, "ScreenSaver::start")
    }
}

impl DiscDrive for LinuxSystemActions {
    fn eject(&self) -> PlatformResult<()> {
        self.run(&self.calls.eject_disc, "DiscDrive::eject")
    }
}

#[cfg(test)]
mod tests;
