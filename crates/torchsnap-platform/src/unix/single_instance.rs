// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One running Torchsnap per user, decided by a Unix socket, on macOS and
//! Linux alike.
//!
//! The first process binds the endpoint and serves it. Every later
//! process finds an answering peer, sends it argv and the working
//! directory as one JSON line and exits.
//!
//! The endpoint, its lock file and the control socket share one run
//! directory per profile ([`run_dir`]). A socket path in it that does not
//! fit a socket address stops the start with an error naming the path.
//!
//! The guard runs before GPUI exists, so launches that arrive before the
//! app attaches its sink wait in a buffer that
//! [`UnixSingleInstance::attach`] drains in arrival order.

use std::fs::{self, File, Permissions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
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

/// The device and inode of the file at `path`, not following a link.
fn file_id(path: &Path) -> Option<(u64, u64)> {
    let metadata = fs::symlink_metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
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
    /// Asks whether a live primary serves the endpoint.
    Ping,
    Launch {
        args: Vec<String>,
        cwd: String,
    },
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
            let request: Request =
                serde_json::from_str(&read_line(&stream)?).map_err(io::Error::other)?;
            if let Request::Launch { args, cwd } = request {
                self.deliver(ForwardedLaunch {
                    args,
                    cwd: PathBuf::from(cwd),
                });
            }
            (&stream).write_all(format!("{REPLY_OK}\n").as_bytes())
        })();
        if let Err(error) = handled {
            log::warn!("single instance: a connection failed: {error}");
        }
    }
}

// =========================================================
// The service
// =========================================================

/// How long each step of the protocol waits.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// A busy primary is retried for this long, and a primary that stays
    /// silent this long is taken over.
    pub retry_window: Duration,
    /// How long a ping waits for its answer.
    pub ping_wait: Duration,
    /// Pause between two attempts.
    pub poll: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retry_window: Duration::from_secs(5),
            ping_wait: Duration::from_secs(1),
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

enum Probe {
    /// A primary answered.
    Alive,
    /// Nobody listens: the file is left over from a process that died.
    Dead,
    /// Something listens or listened but did not answer in time.
    Silent,
}

pub struct UnixSingleInstance {
    run_dir: PathBuf,
    endpoint: PathBuf,
    timing: Timing,
    shared: Arc<Shared>,
    primary: AtomicBool,
    /// The device and inode of the socket file this primary bound. A
    /// successor that took the path over binds a file of its own there,
    /// which this primary must leave alone.
    bound: Mutex<Option<(u64, u64)>>,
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

/// The process's single-instance service with `sinks.on_launch` attached,
/// which also delivers the launches the guard buffered before this point.
/// Without a run directory the service refuses its calls.
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "only macOS builds a platform bundle so far")
)]
pub(crate) fn attached(sinks: &PlatformSinks) -> Arc<dyn SingleInstance> {
    match process_instance() {
        Ok(instance) => {
            instance.attach(sinks.on_launch.clone());
            instance
        }
        Err(error) => {
            log::error!("{:#}", anyhow::Error::new(error));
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
            primary: AtomicBool::new(false),
            bound: Mutex::new(None),
            owner: own_uid(),
        }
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

    fn probe(&self) -> Probe {
        // A listener whose backlog is full refuses like a dead socket on
        // macOS, so a refusal counts only when three tries in a row see it.
        let mut refusals = 0;
        loop {
            match exchange(
                &self.endpoint,
                &Request::Ping,
                self.timing.ping_wait,
                self.owner,
            ) {
                Ok(reply) if reply == REPLY_OK => return Probe::Alive,
                Ok(_) => return Probe::Silent,
                Err(error) => match error.kind() {
                    io::ErrorKind::NotFound => return Probe::Dead,
                    io::ErrorKind::ConnectionRefused => {
                        refusals += 1;
                        if refusals == 3 {
                            return Probe::Dead;
                        }
                        pause(self.timing.poll);
                    }
                    _ => return Probe::Silent,
                },
            }
        }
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
                                log::warn!("single instance: refused a connection, {reason:#}");
                                continue;
                            }
                            let shared = shared.clone();
                            // A connection may stall for its read timeout;
                            // the accept loop must not wait for it.
                            thread::spawn(move || shared.serve_connection(stream));
                        }
                        Err(error) => log::warn!("single instance: accept failed: {error}"),
                    }
                }
            })
            .expect("the operating system starts a thread");
    }

    /// Serializes concurrent starts: without it, two processes that both
    /// find the endpoint stale could remove each other's fresh socket.
    fn lock_endpoint(&self) -> anyhow::Result<File> {
        let lock_path = self.run_dir.join(LOCK_FILE);
        let file = File::create(&lock_path)
            .with_context(|| format!("create the lock file {}", lock_path.display()))?;
        file.lock().context("lock the endpoint")?;
        Ok(file)
    }
}

impl Drop for UnixSingleInstance {
    fn drop(&mut self) {
        if let Err(error) = self.release_endpoint() {
            log::debug!("single instance: {error:#}");
        }
    }
}

impl UnixSingleInstance {
    fn acquire_role(&self) -> anyhow::Result<InstanceRole> {
        for socket in [&self.endpoint, &self.control_socket()] {
            check_socket_path(socket)?;
        }
        prepare_run_dir(&self.run_dir).context("prepare the run directory")?;
        let _lock = self.lock_endpoint()?;
        let deadline = Instant::now() + self.timing.retry_window;
        loop {
            match UnixListener::bind(&self.endpoint) {
                Ok(listener) => {
                    fs::set_permissions(&self.endpoint, Permissions::from_mode(0o600))
                        .context("restrict the endpoint to its owner")?;
                    *self.bound_file() = file_id(&self.endpoint);
                    self.primary.store(true, Ordering::Release);
                    self.serve(listener);
                    return Ok(InstanceRole::Primary);
                }
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("bind {}", self.endpoint.display()));
                }
            }
            match self.probe() {
                Probe::Alive => return Ok(InstanceRole::Secondary),
                Probe::Dead => self.remove_stale_endpoint()?,
                Probe::Silent if Instant::now() >= deadline => {
                    log::warn!(
                        "single instance: taking over {}, its owner stayed silent",
                        self.endpoint.display()
                    );
                    self.remove_stale_endpoint()?;
                }
                Probe::Silent => pause(self.timing.poll),
            }
        }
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

    fn release_endpoint(&self) -> anyhow::Result<()> {
        if !self.primary.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        self.shared.stopped.store(true, Ordering::Release);
        // A successor that found this primary silent may have removed its
        // socket file and bound its own at the path. Under the lock no
        // start is between those two steps, so the file at the path is
        // either still this primary's or the successor's for good. The
        // successor's is left alone, and not connected to either; this
        // primary's accept loop then sleeps on until the process ends.
        let _lock = self.lock_endpoint()?;
        let bound = *self.bound_file();
        if bound.is_none() || file_id(&self.endpoint) != bound {
            log::info!(
                "single instance: {} belongs to a successor, leaving it",
                self.endpoint.display()
            );
            return Ok(());
        }
        // The accept loop sleeps in `accept`; a connection wakes it to see
        // the flag, so it connects before the endpoint goes.
        if let Err(error) = UnixStream::connect(&self.endpoint) {
            log::debug!("cannot wake the accept loop: {error}");
        }
        match fs::remove_file(&self.endpoint) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).with_context(|| format!("remove {}", self.endpoint.display())),
        }
    }

    fn bound_file(&self) -> MutexGuard<'_, Option<(u64, u64)>> {
        self.bound
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn remove_stale_endpoint(&self) -> anyhow::Result<()> {
        match fs::remove_file(&self.endpoint) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => {
                Err(error).with_context(|| format!("remove the stale {}", self.endpoint.display()))
            }
        }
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
