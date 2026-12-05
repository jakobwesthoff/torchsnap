// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and files and revealing them in Finder through `open(1)`,
//! which reports a failure as its exit status.

use std::ffi::OsStr;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Context as _;

use crate::{OpenLimit, Opener, PlatformError, PlatformResult};

pub struct MacOpener;

/// The program that opens things. The absolute path keeps a `PATH` of the
/// user's shell from choosing which `open` runs.
const OPEN_PROGRAM: &str = "/usr/bin/open";

/// Ends the options of `open(1)`. A URL or path a gadget chose may start
/// with `-`, and without this marker `open` reads it as an option such as
/// `-a` or `-b`, which names the application to launch.
const END_OF_OPTIONS: &str = "--";

fn run_open(
    operation: &'static str,
    open: impl FnOnce(&str) -> anyhow::Result<()>,
) -> PlatformResult<()> {
    debug_assert!(
        !crate::macos::is_main_thread(),
        "{operation} blocks on open(1); call it off the main thread"
    );
    open(OPEN_PROGRAM).map_err(|source| PlatformError::failed(operation, source))
}

// =========================================================
// Waiting for open(1) within a limit
//
// open(1) returns once LaunchServices has answered, and nothing
// documents how long that takes: a path on an unresponsive network
// volume or a launch that hangs can hold it. An open with a limit
// looks at open(1) and at its limit every `POLL_INTERVAL` and ends
// open(1) when the limit is reached. What LaunchServices has
// already started goes on without it.
// =========================================================

/// How often an open with a limit looks at open(1) and at its limit.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Why an open stopped waiting for open(1).
#[derive(Debug, Clone, Copy)]
enum Stop {
    Cancelled,
    OutOfTime,
}

impl Stop {
    /// The stop `limit` asks for at `now`, if any. A cancel wins over a
    /// deadline that passed at the same time.
    fn reached(limit: &OpenLimit, now: Instant) -> Option<Self> {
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
    reason = "open(1) reports a failure only through its exit status; callers run off the main thread"
)]
fn open_with(program: &str, args: &[&OsStr], limit: &OpenLimit) -> anyhow::Result<()> {
    // A call whose limit is already reached opens nothing.
    match Stop::reached(limit, Instant::now()) {
        Some(Stop::Cancelled) => anyhow::bail!("open was cancelled before it started"),
        Some(Stop::OutOfTime) => anyhow::bail!("open had no time left and did not start"),
        None => {}
    }

    let bounded = limit.deadline.is_some() || limit.cancel.is_some();
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    // An open that may be ended gets a process group of its own, so that
    // ending it also ends any helper process it may start. An unbounded
    // open is never ended and stays in the caller's group.
    if bounded {
        command.process_group(0);
    }
    // A gadget receives this context as the start of its error, so it
    // keeps the sentence the gadget has always seen.
    let mut child = command.spawn().context("could not start open")?;

    let status = if !bounded {
        child.wait().context("could not wait for open")?
    } else {
        match wait_within(&mut child, limit) {
            Ok(status) => status,
            Err(stop) => return stop_open(child, stop),
        }
    };
    anyhow::ensure!(status.success(), "open exited with {status}");
    Ok(())
}

/// Waits for `child` to exit, or for `limit` to be reached.
#[expect(
    clippy::disallowed_methods,
    reason = "polls open(1) against its limit on the calling thread, which runs off the main thread by contract"
)]
fn wait_within(child: &mut Child, limit: &OpenLimit) -> Result<ExitStatus, Stop> {
    loop {
        // A failing `try_wait` counts as open(1) still running: the limit
        // then ends in `stop_open`, whose reaper waits for it.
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

/// Ends open(1) and its process group after `stop`, and says why.
fn stop_open(mut child: Child, stop: Stop) -> anyhow::Result<()> {
    let group = libc::pid_t::try_from(child.id()).expect("a process id fits pid_t");
    // SAFETY: `killpg` takes plain integers. Only this function and its
    // reaper wait for open(1): the app neither calls `waitpid` on other
    // processes nor ignores SIGCHLD, and tokio reaps only the children it
    // started. So open(1), whose last `try_wait` found no status or failed,
    // is not reaped yet, and its pid, which is its group's id, cannot have
    // passed to another process.
    if unsafe { libc::killpg(group, libc::SIGKILL) } != 0 {
        // open(1) may have exited on its own since the last look.
        log::debug!("open was not killed: {}", std::io::Error::last_os_error());
    }

    match child.try_wait() {
        // open(1) finished on its own before the kill, so its answer stands.
        Ok(Some(status)) if status.signal() != Some(libc::SIGKILL) => {
            anyhow::ensure!(status.success(), "open exited with {status}");
            return Ok(());
        }
        Ok(Some(_killed)) => {}
        Ok(None) | Err(_) => reap_in_background(child),
    }
    match stop {
        Stop::Cancelled => anyhow::bail!("open was cancelled and stopped"),
        Stop::OutOfTime => anyhow::bail!("open did not finish in time and was stopped"),
    }
}

/// Reaps an ended open(1) on a thread of its own. The calling thread does
/// not wait for it: a process blocked in the kernel, such as a path check
/// on an unresponsive network volume, ends only when that call returns.
fn reap_in_background(mut child: Child) {
    let spawned = std::thread::Builder::new()
        .name("torchsnap-open-reaper".into())
        .spawn(move || {
            if let Err(error) = child.wait() {
                log::warn!("cannot wait for a stopped open to exit: {error}");
            }
        });
    if let Err(error) = spawned {
        log::warn!("cannot start a thread to reap a stopped open, which stays a zombie: {error}");
    }
}

fn open_url_via(program: &str, url: &str, limit: &OpenLimit) -> anyhow::Result<()> {
    open_with(
        program,
        &[OsStr::new(END_OF_OPTIONS), OsStr::new(url)],
        limit,
    )
}

fn open_path_via(program: &str, path: &Path, limit: &OpenLimit) -> anyhow::Result<()> {
    open_with(
        program,
        &[OsStr::new(END_OF_OPTIONS), path.as_os_str()],
        limit,
    )
}

fn reveal_path_via(program: &str, path: &Path, limit: &OpenLimit) -> anyhow::Result<()> {
    open_with(
        program,
        &[
            OsStr::new("-R"),
            OsStr::new(END_OF_OPTIONS),
            path.as_os_str(),
        ],
        limit,
    )
}

impl Opener for MacOpener {
    fn open_url(&self, url: &str, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("Opener::open_url", |program| {
            open_url_via(program, url, limit)
        })
    }

    fn open_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("Opener::open_path", |program| {
            open_path_via(program, path, limit)
        })
    }

    fn reveal_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("Opener::reveal_path", |program| {
            reveal_path_via(program, path, limit)
        })
    }
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
