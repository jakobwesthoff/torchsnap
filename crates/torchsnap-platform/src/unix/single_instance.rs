// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One running Torchsnap per user, on macOS and Linux alike.
//!
//! The process that takes the lock file is the primary and holds the lock
//! until it quits or dies, when the kernel frees it. The primary binds
//! the endpoint, a Unix socket, and serves it. Every later process finds
//! the lock taken, sends the primary its argv and working directory as
//! one JSON line and exits.
//!
//! The endpoint, its lock file and the control socket share one run
//! directory per profile ([`run_dir`]). A socket path in it that does not
//! fit a socket address stops the start with an error naming the path.
//!
//! The guard runs before GPUI exists, so launches that arrive before the
//! app attaches its sink wait in a buffer that
//! [`UnixSingleInstance::attach`] drains in arrival order.

use std::fs::{self, File, Permissions, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

use crate::unsupported::Unsupported;
use crate::{
    ForwardedLaunch, InstanceRole, PlatformError, PlatformResult, PlatformSinks, SingleInstance,
};

/// The bundle identifier. It names the app's data directory and the run
/// directory below the system's runtime directory.
const IDENTIFIER: &str = "app.torchsnap";
/// The run directory's name below a profile or the app data directory.
const RUN_DIR: &str = "run";
const ENDPOINT_FILE: &str = "instance.sock";
const LOCK_FILE: &str = "instance.lock";
const CONTROL_FILE: &str = "control.sock";
const PROFILE_DIR_ENV: &str = "TORCHSNAP_PROFILE_DIR";
/// The longest socket path `bind` accepts: `sun_path` less its
/// terminating NUL, 103 bytes on macOS and 107 on Linux.
const MAX_SOCKET_PATH_BYTES: usize =
    size_of::<libc::sockaddr_un>() - std::mem::offset_of!(libc::sockaddr_un, sun_path) - 1;
/// A request or its reply is one short line. The cap stops a stray
/// client from making the primary buffer without end.
const MAX_LINE_BYTES: u64 = 1024 * 1024;

// =========================================================
// The run directory
// =========================================================

/// Where the sockets and the lock of a profile live. `profile` is the
/// value of `TORCHSNAP_PROFILE_DIR`, `runtime_dir` the system's directory
/// for this user's runtime files (`XDG_RUNTIME_DIR`, which macOS does not
/// have) and `app_data_dir` the app's data directory.
///
/// A relative or empty profile is refused: its sockets would depend on
/// the directory the process starts in.
pub fn run_dir(
    profile: Option<&Path>,
    runtime_dir: Option<&Path>,
    app_data_dir: &Path,
) -> anyhow::Result<PathBuf> {
    Ok(match (profile, runtime_dir) {
        (Some(profile), _) => {
            anyhow::ensure!(
                profile.is_absolute(),
                "{PROFILE_DIR_ENV} must be an absolute path, got {:?}",
                profile.display().to_string()
            );
            profile.join(RUN_DIR)
        }
        (None, Some(runtime_dir)) => runtime_dir.join(IDENTIFIER),
        (None, None) => app_data_dir.join(RUN_DIR),
    })
}

/// The run directory of this process.
fn process_run_dir() -> anyhow::Result<PathBuf> {
    let profile = std::env::var_os(PROFILE_DIR_ENV).map(PathBuf::from);
    let app_data_dir = dirs::data_dir()
        .context("the system names no data directory")?
        .join(IDENTIFIER);
    run_dir(
        profile.as_deref(),
        dirs::runtime_dir().as_deref(),
        &app_data_dir,
    )
}

/// Refuses a socket path that does not fit a socket address. `bind` would
/// refuse it too, without naming the path or the limit.
fn check_socket_path(path: &Path) -> anyhow::Result<()> {
    let len = path.as_os_str().len();
    anyhow::ensure!(
        len <= MAX_SOCKET_PATH_BYTES,
        "the socket path {} is {len} bytes long, more than the {MAX_SOCKET_PATH_BYTES} bytes a socket address holds",
        path.display()
    );
    Ok(())
}

/// Creates the run directory private to the user (0700). Its missing
/// parents, such as the app data directory on a first start, get the
/// usual mode.
fn prepare_run_dir(dir: &Path) -> anyhow::Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error).with_context(|| format!("create {}", dir.display())),
    }
}

/// The user id a peer must have: the effective one, since that is what
/// the kernel reports for a connecting process.
fn own_uid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

// =========================================================
// Wire format
// =========================================================

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Request {
    Launch { args: Vec<String>, cwd: String },
}

const REPLY_OK: &str = "ok";

// =========================================================
// Peer check
// =========================================================

/// The effective uid of the peer on the other end of `stream`, as the
/// kernel recorded it at connect.
#[cfg(not(target_os = "linux"))]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;

    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: the descriptor stays open while `stream` is borrowed, and
    // both out-pointers point at live locals.
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The effective uid of the peer on the other end of `stream`, as the
/// kernel recorded it at connect. Linux has no `getpeereid`; its
/// `SO_PEERCRED` reports the same credentials.
#[cfg(target_os = "linux")]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;

    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len =
        libc::socklen_t::try_from(size_of::<libc::ucred>()).expect("a ucred is a few bytes long");
    // SAFETY: the descriptor stays open while `stream` is borrowed, and
    // `credentials` is a live `ucred` whose size `len` holds.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &mut len,
        )
    };
    if result == 0 {
        Ok(credentials.uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Decides whether a peer whose effective uid is `peer` may talk to a
/// primary that serves `owner`. A peer whose credentials cannot be read
/// is refused. The error is the reason to log.
///
/// The endpoint's 0600 mode keeps other users out, but an inheritable ACL
/// entry on a parent directory survives the chmod on macOS. The peer's
/// uid is recorded by the kernel, so it holds then too.
fn check_peer(peer: io::Result<u32>, owner: u32) -> anyhow::Result<()> {
    let uid = peer.context("read the peer's credentials")?;
    anyhow::ensure!(
        uid == owner,
        "its user {uid} is not the primary's user {owner}"
    );
    Ok(())
}

fn read_line(stream: &UnixStream) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(MAX_LINE_BYTES)).read_line(&mut line)?;
    Ok(line)
}

/// Sends `request` and waits for the primary's answer for up to `wait`.
/// Nothing is sent when the peer is not a process of `owner`.
fn exchange(path: &Path, request: &Request, wait: Duration, owner: u32) -> io::Result<String> {
    let mut stream = UnixStream::connect(path)?;
    // The request holds argv and the working directory, which only the
    // user's own primary may read.
    let peer = peer_uid(&stream).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot read the primary's credentials: {error}"),
        )
    })?;
    if peer != owner {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the primary runs as user {peer}, this process as {owner}"),
        ));
    }
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(wait))?;
    let mut line = serde_json::to_vec(request).map_err(io::Error::other)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    read_line(&stream).map(|reply| reply.trim().to_owned())
}

// =========================================================
// Delivery to the app
// =========================================================

type Sink = Arc<dyn Fn(ForwardedLaunch) + Send + Sync>;

/// Launches wait here until the app has a sink, so none is lost between
/// the guard and the app's start.
enum Delivery {
    Buffering(Vec<ForwardedLaunch>),
    Attached(Sink),
}

struct Shared {
    delivery: Mutex<Delivery>,
    stopped: AtomicBool,
}

impl Shared {
    fn delivery(&self) -> MutexGuard<'_, Delivery> {
        // A sink that panicked has not corrupted the buffer or the sink
        // handle, so the next launch may still use them.
        self.delivery
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn deliver(&self, launch: ForwardedLaunch) {
        let mut delivery = self.delivery();
        match &mut *delivery {
            Delivery::Buffering(buffer) => buffer.push(launch),
            Delivery::Attached(sink) => {
                let sink = sink.clone();
                drop(delivery);
                sink(launch);
            }
        }
    }

    fn serve_connection(&self, stream: UnixStream) {
        let handled = (|| -> io::Result<()> {
            // A client that connects and stays silent must not hold a
            // thread of the primary for long.
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.set_write_timeout(Some(Duration::from_secs(2)))?;
            let Request::Launch { args, cwd } =
                serde_json::from_str(&read_line(&stream)?).map_err(io::Error::other)?;
            self.deliver(ForwardedLaunch {
                args,
                cwd: PathBuf::from(cwd),
            });
            (&stream).write_all(format!("{REPLY_OK}\n").as_bytes())
        })();
        if let Err(error) = handled {
            log::warn!(reason:% = error; "Could not handle a connection of another instance: {error}");
        }
    }
}

// =========================================================
// The service
// =========================================================

/// How long a forwarding start waits for the primary.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// A primary that holds the lock but has not bound the endpoint yet is
    /// retried for this long, and its reply is waited for this long.
    pub retry_window: Duration,
    /// Pause between two attempts.
    pub poll: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retry_window: Duration::from_secs(5),
            poll: Duration::from_millis(50),
        }
    }
}

/// The pause between two attempts. The guard and the forwarding second
/// start run before GPUI exists and on no executor, so a blocking sleep
/// is the only wait there is.
#[expect(
    clippy::disallowed_methods,
    reason = "the guard runs before GPUI starts, so there is no timer to wait on"
)]
fn pause(duration: Duration) {
    thread::sleep(duration);
}

pub struct UnixSingleInstance {
    run_dir: PathBuf,
    endpoint: PathBuf,
    timing: Timing,
    shared: Arc<Shared>,
    /// The locked lock file while this process is the primary. Closing
    /// it frees the lock.
    lock: Mutex<Option<File>>,
    /// The effective uid a peer must have to be served.
    owner: u32,
}

/// The instance of this process, or why its run directory is unknown.
static PROCESS_INSTANCE: OnceLock<Result<Arc<UnixSingleInstance>, String>> = OnceLock::new();

/// The instance of this process, shared by the guard that runs before
/// GPUI and the `Platform` built later. Its run directory follows
/// `TORCHSNAP_PROFILE_DIR`.
pub fn process_instance() -> PlatformResult<Arc<UnixSingleInstance>> {
    PROCESS_INSTANCE
        .get_or_init(|| {
            process_run_dir()
                .map(|run_dir| Arc::new(UnixSingleInstance::new(run_dir, Timing::default())))
                .map_err(|error| format!("{error:#}"))
        })
        .clone()
        .map_err(|reason| PlatformError::failed("SingleInstance::acquire", reason))
}

/// The control socket of this process, in the run directory of its
/// single-instance endpoint. The guard has created the directory; the
/// socket file is the control server's to bind.
pub fn control_socket() -> PlatformResult<PathBuf> {
    Ok(process_instance()?.control_socket())
}

/// The run directory of this process, which the guard has created.
pub fn process_run_directory() -> PlatformResult<PathBuf> {
    Ok(process_instance()?.run_dir().to_owned())
}

/// The process's single-instance service with `sinks.on_launch` attached,
/// which also delivers the launches the guard buffered before this point.
/// Without a run directory the service refuses its calls.
pub(crate) fn attached(sinks: &PlatformSinks) -> Arc<dyn SingleInstance> {
    match process_instance() {
        Ok(instance) => {
            instance.attach(sinks.on_launch.clone());
            instance
        }
        Err(error) => {
            let error = anyhow::Error::new(error);
            log::error!(
                reason:% = format_args!("{error:#}");
                "Could not start the single-instance endpoint: {error:#}"
            );
            Arc::new(Unsupported)
        }
    }
}

impl UnixSingleInstance {
    pub fn new(run_dir: PathBuf, timing: Timing) -> Self {
        Self {
            endpoint: run_dir.join(ENDPOINT_FILE),
            run_dir,
            timing,
            shared: Arc::new(Shared {
                delivery: Mutex::new(Delivery::Buffering(Vec::new())),
                stopped: AtomicBool::new(false),
            }),
            lock: Mutex::new(None),
            owner: own_uid(),
        }
    }

    /// The run directory that holds the endpoint, the lock file and the
    /// control socket.
    pub fn run_dir(&self) -> &Path {
        &self.run_dir
    }

    /// The control socket that belongs to this endpoint.
    pub fn control_socket(&self) -> PathBuf {
        self.run_dir.join(CONTROL_FILE)
    }

    /// Hands every launch that waited in the buffer to `sink`, in arrival
    /// order, and sends all later ones to it directly. Attaching again
    /// replaces the sink.
    pub fn attach(&self, sink: Sink) {
        let mut delivery = self.shared.delivery();
        if let Delivery::Buffering(buffer) = &mut *delivery {
            for launch in std::mem::take(buffer) {
                sink(launch);
            }
        }
        *delivery = Delivery::Attached(sink);
    }

    /// Serves the endpoint on its own thread. A connection whose peer is
    /// not `owner` is closed before anything is read from it.
    fn serve(&self, listener: UnixListener) {
        let shared = self.shared.clone();
        let owner = self.owner;
        thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if shared.stopped.load(Ordering::Acquire) {
                        return;
                    }
                    match stream {
                        Ok(stream) => {
                            if let Err(reason) = check_peer(peer_uid(&stream), owner) {
                                log::warn!(reason:% = format_args!("{reason:#}"); "Refused a connection of another instance: {reason:#}");
                                continue;
                            }
                            let shared = shared.clone();
                            // A connection may stall for its read timeout;
                            // the accept loop must not wait for it.
                            thread::spawn(move || shared.serve_connection(stream));
                        }
                        Err(error) => log::warn!(reason:% = error; "Could not accept a connection of another instance: {error}"),
                    }
                }
            })
            .expect("the operating system starts a thread");
    }

    fn lock_file(&self) -> MutexGuard<'_, Option<File>> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for UnixSingleInstance {
    fn drop(&mut self) {
        if let Err(error) = self.release_endpoint() {
            log::debug!(reason:% = format_args!("{error:#}"); "Could not release the single-instance endpoint: {error:#}");
        }
    }
}

impl UnixSingleInstance {
    fn acquire_role(&self) -> anyhow::Result<InstanceRole> {
        for socket in [&self.endpoint, &self.control_socket()] {
            check_socket_path(socket)?;
        }
        prepare_run_dir(&self.run_dir).context("prepare the run directory")?;
        let lock_path = self.run_dir.join(LOCK_FILE);
        let lock = File::create(&lock_path)
            .with_context(|| format!("create the lock file {}", lock_path.display()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(InstanceRole::Secondary),
            Err(TryLockError::Error(error)) => {
                return Err(error).with_context(|| format!("lock {}", lock_path.display()));
            }
        }
        // Only the lock holder binds, so a socket file at the path is left
        // over from a primary that ended without releasing it.
        match fs::remove_file(&self.endpoint) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("remove the stale {}", self.endpoint.display()));
            }
        }
        let listener = UnixListener::bind(&self.endpoint)
            .with_context(|| format!("bind {}", self.endpoint.display()))?;
        fs::set_permissions(&self.endpoint, Permissions::from_mode(0o600))
            .context("restrict the endpoint to its owner")?;
        self.serve(listener);
        *self.lock_file() = Some(lock);
        Ok(InstanceRole::Primary)
    }

    fn forward_launch(&self, launch: &ForwardedLaunch) -> anyhow::Result<()> {
        let request = Request::Launch {
            args: launch.args.clone(),
            cwd: launch.cwd.to_string_lossy().into_owned(),
        };
        let deadline = Instant::now() + self.timing.retry_window;
        loop {
            // The primary may still be starting, so a refused connection
            // is retried until the window ends. A missing reply is not,
            // since the primary may have acted on the request.
            match exchange(
                &self.endpoint,
                &request,
                self.timing.retry_window,
                self.owner,
            ) {
                Ok(reply) if reply == REPLY_OK => return Ok(()),
                Ok(reply) => anyhow::bail!("the primary replied {reply:?}"),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                    ) && Instant::now() < deadline =>
                {
                    pause(self.timing.poll);
                }
                Err(error) => return Err(error).context("reach the primary"),
            }
        }
    }

    /// Removes the endpoint before it frees the lock, so the next primary
    /// never finds its own socket removed.
    fn release_endpoint(&self) -> anyhow::Result<()> {
        let Some(lock) = self.lock_file().take() else {
            return Ok(());
        };
        self.shared.stopped.store(true, Ordering::Release);
        // The accept loop sleeps in `accept`; a connection wakes it to see
        // the flag, so it connects before the endpoint goes.
        if let Err(error) = UnixStream::connect(&self.endpoint) {
            log::debug!(reason:% = error; "Could not wake the accept loop: {error}");
        }
        let removed = match fs::remove_file(&self.endpoint) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).with_context(|| format!("remove {}", self.endpoint.display())),
        };
        drop(lock);
        removed
    }
}

impl SingleInstance for UnixSingleInstance {
    fn acquire(&self) -> PlatformResult<InstanceRole> {
        self.acquire_role()
            .map_err(|source| PlatformError::failed("SingleInstance::acquire", source))
    }

    fn forward(&self, launch: &ForwardedLaunch) -> PlatformResult<()> {
        self.forward_launch(launch)
            .map_err(|source| PlatformError::failed("SingleInstance::forward", source))
    }

    fn release(&self) -> PlatformResult<()> {
        self.release_endpoint()
            .map_err(|source| PlatformError::failed("SingleInstance::release", source))
    }
}

#[cfg(test)]
#[path = "single_instance_tests.rs"]
mod tests;
