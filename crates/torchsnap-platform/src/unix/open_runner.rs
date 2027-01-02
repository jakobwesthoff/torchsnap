// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs the programs that hand a URL, a file or an app to the desktop
//! (`open(1)` on macOS; `xdg-open`, `gio` and the others of the `open`
//! crate's list on Linux) under an [`OpenLimit`].
//!
//! Such a program returns once the desktop has taken the target on, and
//! nothing documents how long that takes: a path on an unresponsive
//! network volume or a launch that hangs can hold it. A run with a limit
//! looks at the program and at its limit every `POLL_INTERVAL`. What the
//! program has already started goes on in any case.
//!
//! The program, and so the app or file viewer it starts, runs in the
//! user's home directory. Torchsnap's own working directory is whatever
//! its starter left it in, and a terminal opened from the launcher would
//! otherwise start there.

use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Context as _;

use crate::OpenLimit;

/// How often a run with a limit looks at the program and at its limit.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// What a run does with its program once the limit is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AtLimit {
    /// Ends the program and its process group. open(1) only waits for
    /// LaunchServices, which goes on without it.
    Stop,
    /// Stops waiting and leaves the program running. A Linux launcher such
    /// as `xdg-open` may still be handing the target over to the app, and
    /// ending it would lose the open.
    #[cfg_attr(
        not(any(target_os = "linux", test)),
        expect(
            dead_code,
            reason = "only the Linux opener and the tests let a launcher run past the limit"
        )
    )]
    LetRun,
}

/// Runs `commands` in their order until one succeeds. The next one runs
/// only when a program is missing or exits with a failure, which is the
/// `open` crate's policy for its list. A run that reaches the limit, or a
/// program that cannot be started for another reason, ends the walk.
/// The error of a walk in which every program failed names each failure.
pub(crate) fn run_until_one_succeeds(
    commands: Vec<Command>,
    limit: &OpenLimit,
    at_limit: AtLimit,
) -> anyhow::Result<()> {
    let mut failures = Vec::new();
    let home = std::env::home_dir();
    for command in commands {
        let command = in_home_directory(command, home.as_deref());
        let name = program_name(&command);
        match run_within(command, limit, at_limit)? {
            Ended::Succeeded => return Ok(()),
            Ended::Missing(error) => {
                // A gadget receives this context as the start of its
                // error, so it keeps the sentence the gadget has always
                // seen on macOS.
                failures.push(anyhow::Error::new(error).context(format!("could not start {name}")));
            }
            Ended::Failed(status) => failures.push(anyhow::anyhow!("{name} exited with {status}")),
        }
    }
    match failures.len() {
        0 => anyhow::bail!("there is no program to open with"),
        1 => Err(failures.remove(0)),
        _ => {
            let each: Vec<String> = failures
                .iter()
                .map(|failure| format!("{failure:#}"))
                .collect();
            anyhow::bail!("{}", each.join("; "))
        }
    }
}

/// `command` set to run in `home`. Without a home directory it keeps the
/// working directory it has.
fn in_home_directory(mut command: Command, home: Option<&Path>) -> Command {
    if let Some(home) = home {
        command.current_dir(home);
    }
    command
}

/// How a program that ran to its end ended.
enum Ended {
    Succeeded,
    /// The program does not exist.
    Missing(std::io::Error),
    Failed(ExitStatus),
}

/// The name the errors give a command's program: its file name.
fn program_name(command: &Command) -> String {
    let program = Path::new(command.get_program());
    program
        .file_name()
        .unwrap_or(program.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Why a run stopped waiting for its program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    Cancelled,
    OutOfTime,
}

impl Stop {
    /// The stop `limit` asks for at `now`, if any. A cancel wins over a
    /// deadline that passed at the same time.
    pub(crate) fn reached(limit: &OpenLimit, now: Instant) -> Option<Self> {
        if limit
            .cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::SeqCst))
        {
            Some(Self::Cancelled)
        } else if limit.deadline.is_some_and(|deadline| now >= deadline) {
            Some(Self::OutOfTime)
        } else {
            None
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "an open reports a failure only through its exit status; callers run off the main thread"
)]
fn run_within(mut command: Command, limit: &OpenLimit, at_limit: AtLimit) -> anyhow::Result<Ended> {
    let name = program_name(&command);
    // A call whose limit is already reached starts nothing.
    match Stop::reached(limit, Instant::now()) {
        Some(Stop::Cancelled) => anyhow::bail!("{name} was cancelled before it started"),
        Some(Stop::OutOfTime) => anyhow::bail!("{name} had no time left and did not start"),
        None => {}
    }

    let bounded = limit.deadline.is_some() || limit.cancel.is_some();
    command.stdin(Stdio::null());
    // A run that may be ended gets a process group of its own, so that
    // ending it also ends any helper process it may start. Any other run
    // stays in the caller's group.
    if bounded && at_limit == AtLimit::Stop {
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Ended::Missing(error));
        }
        Err(error) => return Err(error).context(format!("could not start {name}")),
    };

    let status = if !bounded {
        child
            .wait()
            .with_context(|| format!("could not wait for {name}"))?
    } else {
        match wait_within(&mut child, limit) {
            Ok(status) => status,
            Err(stop) => {
                return match at_limit {
                    AtLimit::Stop => stop_program(child, &name, stop),
                    AtLimit::LetRun => Err(leave_running(child, &name, stop)),
                };
            }
        }
    };
    Ok(ended_with(status))
}

fn ended_with(status: ExitStatus) -> Ended {
    if status.success() {
        Ended::Succeeded
    } else {
        Ended::Failed(status)
    }
}

/// Waits for `child` to exit, or for `limit` to be reached.
#[expect(
    clippy::disallowed_methods,
    reason = "polls the program against its limit on the calling thread, which runs off the main thread by contract"
)]
fn wait_within(child: &mut Child, limit: &OpenLimit) -> Result<ExitStatus, Stop> {
    loop {
        // A failing `try_wait` counts as the program still running: the
        // limit then ends the wait, and the reaper waits for it.
        if let Some(status) = child.try_wait().ok().flatten() {
            return Ok(status);
        }
        let now = Instant::now();
        if let Some(stop) = Stop::reached(limit, now) {
            return Err(stop);
        }
        let pause = limit.deadline.map_or(POLL_INTERVAL, |deadline| {
            POLL_INTERVAL.min(deadline.saturating_duration_since(now))
        });
        std::thread::sleep(pause);
    }
}

/// Ends the program and its process group after `stop`, and says why. A
/// program that exited on its own before the kill keeps its answer.
fn stop_program(mut child: Child, name: &str, stop: Stop) -> anyhow::Result<Ended> {
    let group = libc::pid_t::try_from(child.id()).expect("a process id fits pid_t");
    // SAFETY: `killpg` takes plain integers. Only this function and its
    // reaper wait for the program: the app neither calls `waitpid` on other
    // processes nor ignores SIGCHLD, and tokio reaps only the children it
    // started. So the program, whose last `try_wait` found no status or
    // failed, is not reaped yet, and its pid, which is its group's id,
    // cannot have passed to another process.
    if unsafe { libc::killpg(group, libc::SIGKILL) } != 0 {
        // The program may have exited on its own since the last look.
        log::debug!(program:% = name, reason:% = std::io::Error::last_os_error(); "Could not kill {name}: {}", std::io::Error::last_os_error());
    }

    match child.try_wait() {
        Ok(Some(status)) if status.signal() != Some(libc::SIGKILL) => {
            return Ok(ended_with(status));
        }
        Ok(Some(_killed)) => {}
        Ok(None) | Err(_) => reap_in_background(child, name),
    }
    match stop {
        Stop::Cancelled => anyhow::bail!("{name} was cancelled and stopped"),
        Stop::OutOfTime => anyhow::bail!("{name} did not finish in time and was stopped"),
    }
}

/// Stops waiting for the program after `stop` and leaves it running.
fn leave_running(child: Child, name: &str, stop: Stop) -> anyhow::Error {
    reap_in_background(child, name);
    match stop {
        Stop::Cancelled => anyhow::anyhow!("{name} was cancelled and left running"),
        Stop::OutOfTime => anyhow::anyhow!("{name} did not finish in time and was left running"),
    }
}

/// Reaps a program the run no longer waits for on a thread of its own.
/// The calling thread does not wait for it: a process blocked in the
/// kernel, such as a path check on an unresponsive network volume, ends
/// only when that call returns.
fn reap_in_background(mut child: Child, name: &str) {
    let spawned = std::thread::Builder::new()
        .name("torchsnap-open-reaper".into())
        .spawn(move || {
            if let Err(error) = child.wait() {
                log::warn!(reason:% = error; "Could not wait for an open that nobody waits for any more: {error}");
            }
        });
    if let Err(error) = spawned {
        log::warn!(program:% = name, reason:% = error; "Could not start a thread to reap {name}, which stays a zombie: {error}");
    }
}

#[cfg(test)]
#[path = "open_runner_tests.rs"]
mod tests;
