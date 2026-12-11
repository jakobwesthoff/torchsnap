// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The single-instance guard, the first step of `main`, before the
//! application exists, and what an instance does with the arguments of a
//! launch: its own at the start, and those another process forwards.
//!
//! A second launch hands its argv and working directory to the first and
//! exits 0. With paths the first instance passes them on as files to
//! install (architecture section 5.6, step 2 and 18). With
//! `--show-launcher` it shows the launcher. A plain second launch toggles
//! the launcher, as the launcher shortcut does.
//!
//! A first start puts its paths into the install queue as well, and shows
//! the launcher for `--show-launcher` once the welcome is out of the way.
//! A plain first start shows nothing: the login item, the relaunch after
//! an update and "Restart now" all start the app that way.

use std::path::{Path, PathBuf};

use gpui::App;
use torchsnap_base::error::Chain;
use torchsnap_platform::{ForwardedLaunch, InstanceRole, SingleInstance};

use crate::bridge::open_intake::{self, OpenIntake};
use crate::shell::registry;

/// The flag that asks for the launcher.
const SHOW_LAUNCHER: &str = "--show-launcher";

/// What a launch asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    /// Archive paths to install, absolute. Paths win over a flag.
    Open(Vec<PathBuf>),
    /// `--show-launcher`, without paths.
    ShowLauncher,
    /// Neither paths nor a flag the app knows.
    Toggle,
}

/// Reads argv as the system hands it to the app. The arguments that are
/// not flags are paths, relative ones to `cwd` because the first instance
/// runs elsewhere. Flags the app does not know are ignored.
pub fn route(launch: &ForwardedLaunch) -> LaunchAction {
    let mut paths = Vec::new();
    let mut show_launcher = false;
    for arg in &launch.args {
        if arg == SHOW_LAUNCHER {
            show_launcher = true;
        } else if !arg.is_empty() && !arg.starts_with('-') {
            paths.push(launch.cwd.join(Path::new(arg)));
        }
    }
    if !paths.is_empty() {
        LaunchAction::Open(paths)
    } else if show_launcher {
        LaunchAction::ShowLauncher
    } else {
        LaunchAction::Toggle
    }
}

/// Runs a forwarded launch's `action` on the main thread.
pub fn deliver(action: LaunchAction, cx: &mut App) {
    deliver_to(action, open_intake::intake(), cx);
}

/// Paths go to `intake`, which keeps them until the install model takes
/// them (start step 18). A launch that arrives while the app starts was
/// buffered until the launcher could exist, so a show waits for it.
fn deliver_to(action: LaunchAction, intake: &OpenIntake, cx: &mut App) {
    match action {
        LaunchAction::Open(paths) => intake.push(paths),
        LaunchAction::ShowLauncher => registry::show_launcher_when_ready(cx),
        LaunchAction::Toggle => crate::welcome::toggle_launcher(cx),
    }
}

/// Does what this process's own command line asks of the launcher, in the
/// start step after the welcome (step 21). Its paths reached the install
/// queue in step 18.
pub fn start(cx: &mut App) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let launch = ForwardedLaunch {
        args: std::env::args().skip(1).collect(),
        cwd,
    };
    start_with(route(&launch), cx);
}

/// A first start shows the launcher only when asked to, and not over the
/// welcome, which opened in the step before.
fn start_with(action: LaunchAction, cx: &mut App) {
    if action == LaunchAction::ShowLauncher && !crate::welcome::is_pending(cx) {
        registry::show_launcher_when_ready(cx);
    }
}

/// Tells the person who started the app from a terminal or `open` why it
/// exits. The logger is not up before the guard, so stderr is the only
/// channel.
#[expect(
    clippy::disallowed_macros,
    reason = "the guard runs before the logger starts"
)]
fn report(message: &str) {
    eprintln!("torchsnap: {message}");
}

/// Claims the endpoint through `service`. Returns the exit code when
/// another instance runs and this launch was handed to it, or when the
/// endpoint cannot be claimed: a second instance that went on regardless
/// would start gadgets and rebind the control socket of the first.
pub fn guard_with(service: &dyn SingleInstance, args: Vec<String>, cwd: PathBuf) -> Option<i32> {
    guard_reporting(service, args, cwd, &mut report)
}

/// `guard_with` that hands each line it would print to `report`, so a test
/// can read what a refused start tells the user.
fn guard_reporting(
    service: &dyn SingleInstance,
    args: Vec<String>,
    cwd: PathBuf,
    report: &mut dyn FnMut(&str),
) -> Option<i32> {
    match service.acquire() {
        Ok(InstanceRole::Primary) => None,
        Ok(InstanceRole::Secondary) => match service.forward(&ForwardedLaunch { args, cwd }) {
            Ok(()) => Some(0),
            Err(error) => {
                report(&format!(
                    "cannot reach the running instance: {}",
                    Chain(&error)
                ));
                Some(1)
            }
        },
        Err(error) => {
            report(&format!(
                "cannot claim the single-instance endpoint: {}",
                Chain(&error)
            ));
            Some(1)
        }
    }
}

/// The guard for this process, over the real endpoint.
pub fn guard() -> Option<i32> {
    let service = match crate::platform::single_instance() {
        Ok(service) => service,
        Err(error) => {
            report(&format!(
                "cannot claim the single-instance endpoint: {}",
                Chain(&error)
            ));
            return Some(1);
        }
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    guard_with(&*service, std::env::args().skip(1).collect(), cwd)
}

#[cfg(test)]
#[path = "single_instance_tests.rs"]
mod tests;
