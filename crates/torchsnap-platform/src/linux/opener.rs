// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and files through the desktop's launcher, and revealing a
//! file in the file manager.
//!
//! An open walks the `open` crate's list of launchers (`xdg-open`, `gio
//! open`, `gnome-open`, the KDE ones) and moves to the next only when one
//! is missing or fails. At the limit it stops waiting and leaves the
//! launcher running, since it may still be handing the target over.
//!
//! Revealing is a chain of two steps: the file manager's
//! `org.freedesktop.FileManager1.ShowItems` on the session bus, which
//! opens the folder and selects the file, and when that call fails or
//! there is no bus, opening the folder that holds the file.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use anyhow::Context as _;
use ashpd::zbus;

use crate::unix::open_runner::{AtLimit, POLL_INTERVAL, Stop, run_until_one_succeeds};
use crate::{OpenLimit, Opener, PlatformError, PlatformResult};

use super::LinuxSession;
use super::launch::without_output;

/// The commands that open a target, in the order they are tried.
type OpenCommands = Box<dyn Fn(&OsStr) -> Vec<Command> + Send + Sync>;

pub struct XdgOpener {
    /// The session bus `ShowItems` is called on.
    session_bus: Option<String>,
    commands: OpenCommands,
}

impl XdgOpener {
    pub fn from_session(session: &LinuxSession) -> Self {
        Self {
            session_bus: session.session_bus.clone(),
            commands: Box::new(|target| open::commands(target)),
        }
    }

    fn open(
        &self,
        operation: &'static str,
        target: &OsStr,
        limit: &OpenLimit,
    ) -> PlatformResult<()> {
        let commands = (self.commands)(target)
            .into_iter()
            .map(without_output)
            .collect();
        run_until_one_succeeds(commands, limit, AtLimit::LetRun)
            .map_err(|source| PlatformError::failed(operation, source))
    }
}

impl Opener for XdgOpener {
    fn open_url(&self, url: &str, limit: &OpenLimit) -> PlatformResult<()> {
        self.open("Opener::open_url", OsStr::new(url), limit)
    }

    fn open_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        self.open("Opener::open_path", path.as_os_str(), limit)
    }

    fn reveal_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        match show_items(self.session_bus.as_deref(), path, limit) {
            Ok(()) => Ok(()),
            // The file manager may still show the file, so the folder is
            // not opened as well.
            Err(ShowItemsFailure::Stopped(stop)) => Err(PlatformError::failed(
                "Opener::reveal_path",
                anyhow::anyhow!("the file manager did not answer: {}", describe(stop)),
            )),
            Err(ShowItemsFailure::Unavailable(error)) => {
                log::debug!(
                    path:% = path.display(), reason:% = format_args!("{error:#}"); "Could not show {} in the file manager, so opened its folder: {error:#}",
                    path.display()
                );
                let folder = path.parent().unwrap_or(path);
                self.open("Opener::reveal_path", folder.as_os_str(), limit)
            }
        }
    }
}

fn describe(stop: Stop) -> &'static str {
    match stop {
        Stop::Cancelled => "the reveal was cancelled",
        Stop::OutOfTime => "the reveal ran out of time",
    }
}

// =========================================================
// FileManager1.ShowItems
// =========================================================

enum ShowItemsFailure {
    /// The limit was reached while the call ran.
    Stopped(Stop),
    /// No file manager answered: no bus, no service, or the call failed.
    Unavailable(anyhow::Error),
}

/// Asks the file manager on `session_bus` to show `path` selected in its
/// folder, within `limit`.
fn show_items(
    session_bus: Option<&str>,
    path: &Path,
    limit: &OpenLimit,
) -> Result<(), ShowItemsFailure> {
    if let Some(stop) = Stop::reached(limit, Instant::now()) {
        return Err(ShowItemsFailure::Stopped(stop));
    }
    let session_bus = session_bus
        .ok_or_else(|| ShowItemsFailure::Unavailable(anyhow::anyhow!("the session has no bus")))?;
    let uri = url::Url::from_file_path(path)
        .map_err(|()| {
            ShowItemsFailure::Unavailable(anyhow::anyhow!("{} is no absolute path", path.display()))
        })?
        .to_string();

    let call = async {
        call_show_items(session_bus, &uri)
            .await
            .map_err(ShowItemsFailure::Unavailable)
    };
    let stopped = async { Err(ShowItemsFailure::Stopped(limit_reached(limit).await)) };
    async_io::block_on(futures_lite::future::or(call, stopped))
}

async fn call_show_items(session_bus: &str, uri: &str) -> anyhow::Result<()> {
    let connection = zbus::connection::Builder::address(session_bus)
        .context("read the session bus address")?
        .build()
        .await
        .context("connect to the session bus")?;
    connection
        .call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(vec![uri], ""),
        )
        .await
        .context("call FileManager1.ShowItems")?;
    Ok(())
}

/// Resolves once `limit` is reached, looking every `POLL_INTERVAL`.
async fn limit_reached(limit: &OpenLimit) -> Stop {
    loop {
        if let Some(stop) = Stop::reached(limit, Instant::now()) {
            return stop;
        }
        async_io::Timer::after(POLL_INTERVAL).await;
    }
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
