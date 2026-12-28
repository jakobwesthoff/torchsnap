// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the desktop session offers this process, read once at start.
//! [`super::build`] chooses every Linux service from it.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use ashpd::zbus;

/// What the desktop session offers this process. The only Linux code that
/// reads the desktop session's environment. A field is a fact or a usable
/// handle, never "feature X is on", and exists only where a service's
/// `from_session` reads it. The default is a session that offers nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinuxSession {
    /// The display server GPUI connected to.
    pub display: DisplayServer,
    /// Whether the session names an X display, which on Wayland is
    /// Xwayland's.
    pub x11_display: bool,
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
    /// The folders `PATH` names, in its order.
    pub program_folders: Vec<PathBuf>,
    /// The folders that hold the `.desktop` files of the session's apps, in
    /// priority order: the user's data folder, the system's data folders,
    /// then the export folders of Flatpak and Snap where the data folders
    /// lack them.
    pub application_folders: Vec<PathBuf>,
    /// The languages the user reads, preferred first, as locale names
    /// without encoding such as `de_DE` or `sr@latin`. A `.desktop` file
    /// is shown in the first of them it has a translation for.
    pub languages: Vec<String>,
    /// The names of this process's environment variables that start with
    /// `TORCHSNAP_`, such as `TORCHSNAP_PROFILE_DIR`. They configure this
    /// Torchsnap only: an app it starts, Torchsnap itself among them,
    /// gets the environment without them.
    pub own_variables: Vec<OsString>,
    /// The names programs hold on the session bus at start, such as
    /// `org.gnome.Shell`. They tell which of a desktop's services run.
    pub bus_names: BTreeSet<String>,
    /// What logind, systemd's login manager, offers this user. `None`
    /// without logind.
    pub logind: Option<LogindOffers>,
    /// The device of the first optical drive, such as `/dev/sr0`.
    pub optical_drive: Option<PathBuf>,
}

/// Which actions logind can carry out, as its `CanSuspend`, `CanReboot`
/// and `CanPowerOff` answer at start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogindOffers {
    pub suspend: bool,
    pub reboot: bool,
    pub power_off: bool,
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
        let names: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
        let session = Self::from_variables(display, &names, |name| std::env::var_os(name));
        Self {
            bus_names: session
                .session_bus
                .as_deref()
                .map(bus_names)
                .unwrap_or_default(),
            logind: logind_offers(),
            optical_drive: optical_drive(Path::new("/sys/class/block")),
            ..session
        }
    }

    /// The session of an environment that holds the variables `names`,
    /// whose values `variable` answers by name. It knows nothing of the
    /// buses and the drives, which are no variables. Tests hand in a
    /// made-up environment.
    fn from_variables(
        display: DisplayServer,
        names: &[OsString],
        variable: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        let program_folders: Vec<PathBuf> =
            std::env::split_paths(&variable("PATH").unwrap_or_default()).collect();
        let runtime_dir = variable("XDG_RUNTIME_DIR").map(PathBuf::from);
        Self {
            display,
            x11_display: variable("DISPLAY").is_some_and(|name| !name.is_empty()),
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
            gio: find_program(&program_folders, Path::new("gio")),
            systemd_run: runtime_dir
                .as_deref()
                .filter(|runtime_dir| user_manager_runs(runtime_dir))
                .and_then(|_| find_program(&program_folders, Path::new("systemd-run"))),
            session_bus: session_bus_address(
                variable("DBUS_SESSION_BUS_ADDRESS"),
                runtime_dir.as_deref(),
            ),
            application_folders: application_folders(&variable),
            languages: languages(&variable),
            own_variables: names
                .iter()
                .filter(|name| name.as_encoded_bytes().starts_with(b"TORCHSNAP_"))
                .cloned()
                .collect(),
            program_folders,
            bus_names: BTreeSet::new(),
            logind: None,
            optical_drive: None,
        }
    }
}

// =========================================================
// Buses and drives
// =========================================================

/// The names held on the bus at `address`. Without an answer the session
/// offers none of the services behind them.
fn bus_names(address: &str) -> BTreeSet<String> {
    let names = async_io::block_on(async {
        let connection = zbus::connection::Builder::address(address)
            .context("read the session bus address")?
            .build()
            .await
            .context("connect to the session bus")?;
        let reply = connection
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "ListNames",
                &(),
            )
            .await
            .context("list the names on the session bus")?;
        reply
            .body()
            .deserialize::<BTreeSet<String>>()
            .context("read the names on the session bus")
    });
    names.unwrap_or_else(|error: anyhow::Error| {
        log::warn!("cannot tell which services the session runs: {error:#}");
        BTreeSet::new()
    })
}

/// What logind on the system bus offers, `None` when it does not answer.
fn logind_offers() -> Option<LogindOffers> {
    let offers = async_io::block_on(async {
        let connection = zbus::Connection::system()
            .await
            .context("connect to the system bus")?;
        let can = async |question: &str| -> anyhow::Result<bool> {
            let reply = connection
                .call_method(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1",
                    Some("org.freedesktop.login1.Manager"),
                    question,
                    &(),
                )
                .await
                .with_context(|| format!("ask logind {question}"))?;
            let answer: String = reply
                .body()
                .deserialize()
                .with_context(|| format!("read the answer of logind to {question}"))?;
            Ok(can_work(&answer))
        };
        anyhow::Ok(LogindOffers {
            suspend: can("CanSuspend").await?,
            reboot: can("CanReboot").await?,
            power_off: can("CanPowerOff").await?,
        })
    });
    offers
        .inspect_err(|error| log::info!("logind offers nothing: {error:#}"))
        .ok()
}

/// Whether an action logind answers `answer` for can work. Besides `na`
/// (the computer can't) and `no` (the user may not), the answers can
/// change while Torchsnap runs or lead to a password question.
fn can_work(answer: &str) -> bool {
    !matches!(answer, "na" | "no")
}

/// The device of the first drive for optical discs, which the kernel
/// names `sr0`, `sr1` and so on below `block_devices`.
fn optical_drive(block_devices: &Path) -> Option<PathBuf> {
    std::fs::read_dir(block_devices)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("sr"))
        .min()
        .map(|name| Path::new("/dev").join(name))
}

// =========================================================
// Applications folders
// =========================================================

/// The export folders of the sandboxed app formats, which their installers
/// usually add to `XDG_DATA_DIRS`. Each is added where the session's data
/// folders lack it. The first is below the home folder.
const FLATPAK_USER_EXPORTS: &str = ".local/share/flatpak/exports/share";
const FLATPAK_SYSTEM_EXPORTS: &str = "/var/lib/flatpak/exports/share";
const SNAP_EXPORTS: &str = "/var/lib/snapd/desktop";

/// The `applications` folders of the XDG data folders, in the order of the
/// XDG base directory specification and with its defaults.
fn application_folders(variable: &impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let home = variable("HOME").map(PathBuf::from);
    let non_empty = |name: &str| variable(name).filter(|value| !value.is_empty());

    let data_home = non_empty("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
    let data_dirs: Vec<PathBuf> = std::env::split_paths(
        &non_empty("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into()),
    )
    .filter(|folder| folder.is_absolute())
    .collect();

    let mut folders: Vec<PathBuf> = data_home.into_iter().chain(data_dirs).collect();
    let exports = [
        home.map(|home| home.join(FLATPAK_USER_EXPORTS)),
        Some(PathBuf::from(FLATPAK_SYSTEM_EXPORTS)),
        Some(PathBuf::from(SNAP_EXPORTS)),
    ];
    for export in exports.into_iter().flatten() {
        if !folders.contains(&export) {
            folders.push(export);
        }
    }
    folders
        .into_iter()
        .map(|folder| folder.join("applications"))
        .collect()
}

// =========================================================
// Languages
// =========================================================

/// The languages of gettext's order: the list in `LANGUAGE`, then the
/// first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set. The C locale
/// names no language.
fn languages(variable: &impl Fn(&str) -> Option<OsString>) -> Vec<String> {
    let text = |name: &str| {
        variable(name)
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty())
    };
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(text);
    let listed = text("LANGUAGE").unwrap_or_default();

    let mut languages: Vec<String> = Vec::new();
    for name in listed.split(':').chain(locale.as_deref()) {
        let language = without_encoding(name);
        if !language.is_empty()
            && language != "C"
            && language != "POSIX"
            && !languages.contains(&language)
        {
            languages.push(language);
        }
    }
    languages
}

/// `de_DE.UTF-8` as `de_DE`, keeping a modifier: `sr_RS.UTF-8@latin` as
/// `sr_RS@latin`.
fn without_encoding(locale: &str) -> String {
    let (name, modifier) = match locale.split_once('@') {
        Some((name, modifier)) => (name, Some(modifier)),
        None => (locale, None),
    };
    let name = name.split_once('.').map_or(name, |(name, _encoding)| name);
    match modifier {
        Some(modifier) => format!("{name}@{modifier}"),
        None => name.to_owned(),
    }
}

/// Whether the user's systemd instance runs: it listens on `private` in
/// its folder below the runtime folder for as long as it runs. Reading a
/// file is cheaper at start than asking `systemctl --user`.
fn user_manager_runs(runtime_dir: &Path) -> bool {
    runtime_dir.join("systemd/private").exists()
}

/// The session bus's address: the one the session names, else the socket
/// `bus` in the runtime folder, which is where zbus looks as well when the
/// session names none.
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

/// The first executable file named `name` in `folders`, the way a shell
/// finds a command.
pub(super) fn find_program(folders: &[PathBuf], name: &Path) -> Option<PathBuf> {
    folders
        .iter()
        .map(|folder| folder.join(name))
        .find(|candidate| is_executable(candidate))
}

/// Whether `path` is a file someone may execute.
pub(super) fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
