// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The single-instance guard, the first step of `main`, before the
//! application exists, and what the running instance does with a launch
//! another process forwards.
//!
//! A second launch hands its argv and working directory to the first and
//! exits 0. Without paths the first instance shows the launcher; with
//! paths it passes them on as files to install (architecture section 5.6,
//! step 2 and 18).

use std::path::{Path, PathBuf};

use gpui::App;
use torchsnap_core::error::Chain;
use torchsnap_platform::{ForwardedLaunch, InstanceRole, SingleInstance};

use crate::bridge::open_intake::{self, OpenIntake};
use crate::windows;

/// What the running instance does with a forwarded launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    ShowLauncher,
    /// Archive paths to install, absolute.
    Open(Vec<PathBuf>),
}

/// Reads argv as the system hands it to the app: the arguments that are
/// not flags are paths, relative ones to `cwd` because the first instance
/// runs elsewhere.
pub fn route(launch: &ForwardedLaunch) -> LaunchAction {
    let paths: Vec<PathBuf> = launch
        .args
        .iter()
        .filter(|arg| !arg.is_empty() && !arg.starts_with('-'))
        .map(|arg| launch.cwd.join(Path::new(arg)))
        .collect();
    if paths.is_empty() {
        LaunchAction::ShowLauncher
    } else {
        LaunchAction::Open(paths)
    }
}

/// Runs `action` on the main thread.
pub fn deliver(action: LaunchAction, cx: &mut App) {
    deliver_to(action, open_intake::intake(), cx);
}

/// Paths go to `intake`, which keeps them until the install model takes
/// them (start step 18).
fn deliver_to(action: LaunchAction, intake: &OpenIntake, cx: &mut App) {
    match action {
        LaunchAction::ShowLauncher => windows::launcher::session::show(cx),
        LaunchAction::Open(paths) => intake.push(paths),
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
#[cfg(target_os = "macos")]
pub fn guard() -> Option<i32> {
    let service = match torchsnap_platform::macos::single_instance::process_instance() {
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

// TODO: a Linux guard over a platform implementation of the same trait.
#[cfg(not(target_os = "macos"))]
pub fn guard() -> Option<i32> {
    None
}

#[cfg(test)]
#[path = "single_instance_tests.rs"]
mod tests;
