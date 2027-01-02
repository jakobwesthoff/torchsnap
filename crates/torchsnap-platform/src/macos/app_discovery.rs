// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installed applications, found through the Spotlight index.
//!
//! `mdfind` lists every application bundle and each bundle's `Info.plist`
//! gives its display name. Menu-bar and background
//! apps (`LSUIElement`, `LSBackgroundOnly`) stay in the list because users
//! start them from the launcher on purpose, such as Alfred or Screenshot.
//!
//! Spotlight also returns bundles nested inside other apps. A nested
//! bundle stays when it sits directly in a folder named `Applications`,
//! as Xcode's tools do in `Contents/Applications/`. Any other nested
//! bundle, such as a login item or helper, is a part of its host app and
//! is left out.
//!
//! Discovery that ends with no application is an error, never an empty
//! list: the caller replaces its app list and deletes its cached icons
//! when discovery succeeds.
//!
//! An `mdfind` run that takes longer than 30 seconds fails and the child
//! is killed, as a hung run would keep the app launcher from refreshing
//! for good. The helpers return `anyhow` errors that chain their context,
//! and only `applications` turns one into a `PlatformError`.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context as _;

use crate::macos::is_main_thread;
use crate::{AppDiscovery, DiscoveredApp, PlatformError, PlatformResult};

/// How long an `mdfind` run may take before it counts as failed.
const MDFIND_TIMEOUT: Duration = Duration::from_secs(30);

/// How often `output_within` looks at the child.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// How long `output_within` waits for a killed child to be reaped.
const REAP_GRACE: Duration = Duration::from_secs(1);

/// Spotlight query matching every application bundle.
const APP_BUNDLE_QUERY: &str = "kMDItemContentType == 'com.apple.application-bundle'";

/// Discovers macOS applications via Spotlight (`mdfind`) and `Info.plist`
/// metadata parsing.
pub struct MacAppDiscovery;

impl AppDiscovery for MacAppDiscovery {
    fn applications(&self) -> PlatformResult<Vec<DiscoveredApp>> {
        debug_assert!(
            !is_main_thread(),
            "AppDiscovery::applications waits for mdfind; call it off the main thread"
        );
        discover_from(|| Mdfind::query(APP_BUNDLE_QUERY))
            .map_err(|source| PlatformError::failed("AppDiscovery::applications", source))
    }
}

/// Run `query` for the application bundle paths and build the app list
/// from them.
///
/// A list without a single app is an error. The caller replaces its app
/// list and deletes its cached icons on `Ok`, so an empty `Ok` would wipe
/// both.
///
/// Taking the query as a parameter lets tests answer it without running
/// `mdfind`.
fn discover_from(
    query: impl FnOnce() -> anyhow::Result<Vec<PathBuf>>,
) -> anyhow::Result<Vec<DiscoveredApp>> {
    let paths = query().context("query Spotlight for application bundles")?;
    let apps = apps_from_bundle_paths(&paths);

    anyhow::ensure!(
        !apps.is_empty(),
        "no application bundle left of {} Spotlight results",
        paths.len()
    );

    Ok(apps)
}

// =========================================================
// Bundle selection
// =========================================================

/// Whether an app path has an `Applications` folder anywhere above the
/// bundle.
///
/// This covers `/Applications/`, `/System/Applications/`,
/// `~/Applications/` and `/System/Library/CoreServices/Applications/`
/// (Keychain Access). It also admits the `Contents/Applications/` folder
/// of any app, which lists Finder's AirDrop although Finder itself sits
/// outside an Applications folder.
fn is_in_applications_dir(path: &Path) -> bool {
    path.to_string_lossy().contains("/Applications/")
}

/// Whether a bundle is embedded in another app as one of its parts.
///
/// Each `.app` bundle below the outermost one must sit directly in a
/// folder named `Applications`. A login item in
/// `Contents/Library/LoginItems/` or a helper in `Contents/Frameworks/`
/// fails that, and so does any app nested inside such a helper.
///
/// `path` ends in the bundle's own `.app` component, as the Spotlight
/// content-type query returns.
fn is_embedded_helper(path: &Path) -> bool {
    let components: Vec<&OsStr> = path.components().map(|c| c.as_os_str()).collect();
    let bundle_indices: Vec<usize> = components
        .iter()
        .enumerate()
        .filter(|(_, name)| Path::new(name).extension() == Some(OsStr::new("app")))
        .map(|(index, _)| index)
        .collect();

    bundle_indices.windows(2).any(|pair| {
        let (outer, inner) = (pair[0], pair[1]);
        let parent = inner - 1;
        parent == outer || components[parent] != "Applications"
    })
}

/// Read an app bundle's `Contents/Info.plist` and build its
/// `DiscoveredApp`. Whether the bundle is listed at all is decided by
/// `apps_from_bundle_paths`.
fn try_discover_app(path: &Path) -> anyhow::Result<DiscoveredApp> {
    let plist_path = path.join("Contents/Info.plist");
    let info: plist::Dictionary = plist::from_file(&plist_path)
        .with_context(|| format!("read the Info.plist of {}", path.display()))?;

    // The localized CFBundleDisplayName is what the user knows the app by.
    // CFBundleName is the shorter internal name, and the file name without
    // `.app` is the last resort.
    let name = info
        .get("CFBundleDisplayName")
        .and_then(|v| v.as_string())
        .or_else(|| info.get("CFBundleName").and_then(|v| v.as_string()))
        .map(String::from)
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        });

    Ok(DiscoveredApp {
        // Two copies of one app are two entries.
        id: path.to_string_lossy().into_owned(),
        name,
        path: path.to_owned(),
        keywords: Vec::new(),
    })
}

/// Build the app list from the bundle paths Spotlight returned.
fn apps_from_bundle_paths(paths: &[PathBuf]) -> Vec<DiscoveredApp> {
    let mut apps = Vec::with_capacity(paths.len());

    for path in paths {
        // Only apps in known application directories. This skips system
        // agents in /System/Library/CoreServices/, framework helpers and
        // other bundles a user cannot launch.
        if !is_in_applications_dir(path) {
            continue;
        }

        // A bundle nested in another app outside an Applications folder
        // is a part of that app, such as a login item or helper.
        if is_embedded_helper(path) {
            continue;
        }

        match try_discover_app(path) {
            Ok(app) => apps.push(app),
            // One unreadable bundle must not abort the whole discovery.
            Err(error) => {
                log::warn!(path:% = path.display(), reason:% = format_args!("{error:#}"); "Skipped the application {}: {error:#}", path.display())
            }
        }
    }

    apps
}

// =========================================================
// The mdfind process
// =========================================================

/// Thin wrapper around the macOS `mdfind` Spotlight CLI.
struct Mdfind;

impl Mdfind {
    /// Run a Spotlight query and return one path per result line.
    fn query(predicate: &str) -> anyhow::Result<Vec<PathBuf>> {
        query_command(Command::new("mdfind").arg(predicate), MDFIND_TIMEOUT)
    }
}

/// Run a query command and return one path per output line.
fn query_command(command: &mut Command, limit: Duration) -> anyhow::Result<Vec<PathBuf>> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = output_within(command, limit).context("run the query")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("{program} exited with {}: {stderr}", output.status);
    }

    let stdout = String::from_utf8(output.stdout)
        .with_context(|| format!("decode {program} output as UTF-8"))?;

    Ok(stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect())
}

/// Read a child's pipe to its end on a thread of its own. A pipe nobody
/// reads fills up and blocks the child, which would look like a hang.
fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

/// Run `command` to completion and return its output, or fail when it is
/// not done within `limit`.
///
/// The run is done when the child has exited and both of its pipes have
/// reached their end. A descendant that outlives the child and keeps a
/// pipe open therefore counts against the limit too, and the call never
/// returns partial output. On expiry the child gets SIGKILL and
/// `REAP_GRACE` to be reaped, so a child that ignores the signal cannot
/// hold the caller up past that.
#[expect(
    clippy::disallowed_methods,
    reason = "polls the child against a deadline on the calling thread, which the blocking pool provides; a hung mdfind must be killed, which Command::output cannot do"
)]
fn output_within(command: &mut Command, limit: Duration) -> anyhow::Result<Output> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawn {program} process"))?;
    let stdout = drain(child.stdout.take().expect("stdout is piped"));
    let stderr = drain(child.stderr.take().expect("stderr is piped"));
    let deadline = Instant::now() + limit;

    let mut exit_status = None;
    loop {
        // A failing `try_wait` counts as a child still running: the
        // deadline then ends in the kill path, which reaps it.
        exit_status = exit_status.or(child.try_wait().ok().flatten());
        if let Some(status) = exit_status
            && stdout.is_finished()
            && stderr.is_finished()
        {
            // Both readers are finished, so joining cannot block.
            return Ok(Output {
                status,
                stdout: finished_bytes(stdout, &program).context("collect stdout")?,
                stderr: finished_bytes(stderr, &program).context("collect stderr")?,
            });
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(POLL_INTERVAL);
    }

    // A child that exited on its own between the last poll and now
    // cannot be killed, which is the outcome wanted.
    if let Err(error) = child.kill() {
        log::debug!(program:% = program, reason:% = error; "Could not kill {program}: {error}");
    }
    let (reaped_tx, reaped_rx) = mpsc::channel();
    let waited_for = program.clone();
    thread::spawn(move || {
        if let Err(error) = child.wait() {
            log::warn!(program:% = waited_for, reason:% = error; "Could not wait for {waited_for} to exit: {error}");
        }
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the receiver stops waiting after the grace period, so a send can find it gone"
        )]
        let _ = reaped_tx.send(());
    });
    if reaped_rx.recv_timeout(REAP_GRACE).is_err() {
        log::warn!(program:% = program; "Gave up waiting for {program}, still running {REAP_GRACE:?} after it was killed");
    }

    anyhow::bail!("{program} did not finish within {limit:?}")
}

/// The bytes of a reader that has finished.
fn finished_bytes(
    reader: thread::JoinHandle<io::Result<Vec<u8>>>,
    program: &str,
) -> anyhow::Result<Vec<u8>> {
    // The panic payload is an arbitrary `Box<dyn Any>`, not an error, so
    // only the fact that the thread panicked is reported.
    #[expect(
        clippy::map_err_ignore,
        reason = "the payload is an arbitrary `Box<dyn Any>`, so there is no cause to keep"
    )]
    let read = reader
        .join()
        .map_err(|_| anyhow::anyhow!("reader thread of {program} panicked"))?;
    read.with_context(|| format!("read {program} output"))
}

#[cfg(test)]
#[path = "app_discovery_tests.rs"]
mod tests;
