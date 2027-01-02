// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The single-instance guard, the first step of `main`, before the
//! application exists, and what an instance does with the arguments of a
//! launch: its own at the start, and those another process forwards.
//!
//! A second launch hands its argv and working directory to the first and
//! exits 0. With paths the first instance passes them on as files to
//! install. With
//! `--show-launcher` it shows the launcher, and with `--trigger` it does
//! what a gadget's shortcut does. A plain second launch toggles the
//! launcher, as the launcher shortcut does.
//!
//! A test instance without a profile of its own is refused before any of
//! this, so it reaches no running instance.
//!
//! A first start puts its paths into the install queue as well, and does
//! what `--show-launcher` and `--trigger` ask for unless the welcome opened.
//! A plain first start shows nothing: the login item, the relaunch after
//! an update and "Restart now" all start the app that way.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::App;
use torchsnap_base::app_dirs::test_instance_from_env;
use torchsnap_base::error::Chain;
use torchsnap_platform::{ForwardedLaunch, InstanceRole, PlatformResult, SingleInstance};

use crate::bridge::open_intake::{self, OpenIntake};
use crate::shell::registry;

/// The flag that asks for the launcher.
const SHOW_LAUNCHER: &str = "--show-launcher";

/// The option that triggers a gadget's shortcut. The argument after it
/// names the shortcut as `<gadget id>/<shortcut id>`.
const TRIGGER: &str = "--trigger";

/// The command that triggers the shortcut `shortcut` of `gadget`, for a
/// shortcut of the desktop to run.
pub fn trigger_command(gadget: &str, shortcut: &str) -> String {
    format!("torchsnap {TRIGGER} {gadget}/{shortcut}")
}

/// What a launch asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    /// Archive paths to install, absolute. Paths win over a flag.
    Open(Vec<PathBuf>),
    /// `--trigger`, without paths. Neither id is checked: the gadget host
    /// knows which exist.
    Trigger { gadget: String, shortcut: String },
    /// `--show-launcher`, with neither of the above.
    ShowLauncher,
    /// Neither paths nor a flag the app knows.
    Toggle,
}

/// Reads argv as the system hands it to the app. The arguments that are
/// not flags are paths, relative ones to `cwd` because the first instance
/// runs elsewhere. Flags the app does not know are ignored. A `--trigger`
/// without a complete value names a shortcut no gadget has, so it is
/// reported like any other unknown one.
pub fn route(launch: &ForwardedLaunch) -> LaunchAction {
    let mut paths = Vec::new();
    let mut trigger = None;
    let mut show_launcher = false;
    let mut args = launch.args.iter();
    while let Some(arg) = args.next() {
        if arg == SHOW_LAUNCHER {
            show_launcher = true;
        } else if arg == TRIGGER {
            let named = args.next().map(String::as_str).unwrap_or_default();
            let (gadget, shortcut) = named.split_once('/').unwrap_or((named, ""));
            trigger = Some(LaunchAction::Trigger {
                gadget: gadget.to_owned(),
                shortcut: shortcut.to_owned(),
            });
        } else if !arg.is_empty() && !arg.starts_with('-') {
            paths.push(launch.cwd.join(Path::new(arg)));
        }
    }
    if !paths.is_empty() {
        LaunchAction::Open(paths)
    } else if let Some(trigger) = trigger {
        trigger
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
/// them. A launch that arrives while the app starts was
/// buffered until the launcher could exist, so a show waits for it.
fn deliver_to(action: LaunchAction, intake: &OpenIntake, cx: &mut App) {
    match action {
        LaunchAction::Open(paths) => intake.push(paths),
        LaunchAction::Trigger { gadget, shortcut } => {
            crate::models::shortcuts::trigger(gadget, shortcut, cx);
        }
        LaunchAction::ShowLauncher => registry::show_launcher_when_ready(cx),
        LaunchAction::Toggle => crate::windows::welcome::lifecycle::toggle_launcher(cx),
    }
}

/// Does what this process's own command line asks for, in the
/// `command_line` step of the start. Its paths reached the install queue
/// in the `attach_intake` step.
pub fn start(cx: &mut App) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let launch = ForwardedLaunch {
        args: std::env::args().skip(1).collect(),
        cwd,
    };
    start_with(route(&launch), cx);
}

/// A first start shows the launcher or triggers a shortcut only when asked
/// to, and not over the welcome, which opened in the step before.
fn start_with(action: LaunchAction, cx: &mut App) {
    if crate::windows::welcome::lifecycle::is_pending(cx) {
        return;
    }
    match action {
        LaunchAction::ShowLauncher => registry::show_launcher_when_ready(cx),
        LaunchAction::Trigger { gadget, shortcut } => {
            crate::models::shortcuts::trigger(gadget, shortcut, cx);
        }
        LaunchAction::Open(_) | LaunchAction::Toggle => {}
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
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    guard_process(
        test_instance_from_env(),
        crate::app::platform::single_instance,
        std::env::args().skip(1).collect(),
        cwd,
        &mut report,
    )
}

/// [`guard`] with what it reads from the process given: `test_instance` is
/// what [`test_instance_from_env`] returned, and `endpoint` resolves the
/// single-instance service.
///
/// A refused test instance ends here, before `endpoint` runs: claiming the
/// endpoint creates the run directory and can hand this launch to the
/// Torchsnap of the user.
fn guard_process(
    test_instance: anyhow::Result<bool>,
    endpoint: impl FnOnce() -> PlatformResult<Arc<dyn SingleInstance>>,
    args: Vec<String>,
    cwd: PathBuf,
    report: &mut dyn FnMut(&str),
) -> Option<i32> {
    if let Err(refused) = test_instance {
        report(&format!("{refused:#}"));
        return Some(1);
    }
    let service = match endpoint() {
        Ok(service) => service,
        Err(error) => {
            report(&format!(
                "cannot claim the single-instance endpoint: {}",
                Chain(&error)
            ));
            return Some(1);
        }
    };
    guard_reporting(&*service, args, cwd, report)
}

#[cfg(test)]
#[path = "single_instance_tests.rs"]
mod tests;
