// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One running Torchsnap per user, decided by a Unix socket.
//!
//! The first process binds the endpoint and serves it. Every later
//! process finds an answering peer, sends it argv and the working
//! directory as one JSON line and exits. The endpoint is a file in the
//! app's data directory, or in a short `ts-<hash>/` directory below the
//! user's temporary directory (`/var/folders/.../T/`, which only the
//! user can write; the guard refuses it otherwise) when
//! `TORCHSNAP_PROFILE_DIR` names a throw-away profile or the data
//! directory path is too long for a socket (`sun_path` holds 104 bytes
//! including the terminating NUL). Only when the system names no
//! temporary directory, or its path leaves no room, does the short
//! directory fall back to `/tmp/torchsnap-<uid>-<hash>/`.
//!
//! The endpoint name differs from the one the Tauri build's plugin used
//! (`/tmp/app_torchsnap_si.sock`), so a 0.16 instance and this build do
//! not mistake each other for the primary.
//!
//! The guard runs before GPUI exists, so launches that arrive before the
//! app attaches its sink wait in a buffer that [`MacSingleInstance::attach`]
//! drains in arrival order.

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

use crate::{
    ForwardedLaunch, InstanceRole, PlatformError, PlatformResult, SingleInstance, SocketHome,
    SocketLocation,
};

/// The bundle identifier, which names the app's data directory.
const IDENTIFIER: &str = "app.torchsnap";
const ENDPOINT_FILE: &str = "single-instance.sock";
const CONTROL_FILE: &str = "control.sock";
/// The longest socket path `bind` accepts: `sun_path` is 104 bytes and
/// the last one is the NUL.
const MAX_SOCKET_PATH: usize = 103;
const PROFILE_DIR_ENV: &str = "TORCHSNAP_PROFILE_DIR";
/// A request or its reply is one short line. The cap stops a stray
/// client from making the primary buffer without end.
const MAX_LINE: u64 = 1024 * 1024;

// =========================================================
// Endpoint location
// =========================================================

/// FNV-1a over the path's bytes. `DefaultHasher` makes no promise to
/// give the same hash in two builds, and two processes must agree on the
/// directory name.
fn short_hash(path: &Path) -> u32 {
    path.as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
        })
}

/// The directory of the current user's temporary files, which only that
/// user can enter. `None` when the system names none.
fn user_temp_dir() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    let mut buffer = [0_u8; libc::PATH_MAX as usize];
    // SAFETY: the buffer is writable for the length passed, and `confstr`
    // writes at most that many bytes including the terminating NUL.
    let needed = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    // 0 is a failure; a result longer than the buffer was cut short.
    if needed == 0 || needed > buffer.len() {
        return None;
    }
    let path = Path::new(std::ffi::OsStr::from_bytes(&buffer[..needed - 1]));
    path.is_absolute()
        .then(|| path.to_path_buf())
        .and_then(|path| trusted_temp_dir(&path, own_uid()))
}

/// `path` if it can serve as the user's temporary directory: a real
/// directory (not a link) of `euid` that no one else can write to, so that
/// nobody else can replace what the short directories below it hold.
/// Anything else makes the sockets use the shared `/tmp`, where the same
/// checks apply to every directory.
fn trusted_temp_dir(path: &Path, euid: u32) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.file_type().is_dir() && meta.uid() == euid && meta.mode() & 0o022 == 0)
        .then(|| path.to_path_buf())
}

/// The name of a short socket directory: `ts-` and the anchor's hash.
fn short_name(anchor: &Path) -> String {
    format!("ts-{:08x}", short_hash(anchor))
}

/// The room the sockets of one profile need below their short directory:
/// the longest of the endpoint and the control socket with its private
/// directory, plus the separator before the file name.
const SHORT_DIR_ROOM: usize = 1 + {
    let endpoint = ENDPOINT_FILE.len();
    let control = CONTROL_FILE.len() + CONTROL_PRIVATE_DIR_RESERVE;
    if endpoint > control {
        endpoint
    } else {
        control
    }
};

/// The short directory of the sockets that belong to `anchor`: below
/// `user_temp`, as long as the longest socket of the profile fits. The
/// choice does not depend on which socket is asked for, so all sockets of
/// one profile share a directory. Without a usable `user_temp` it is a
/// directory of the shared `/tmp`, whose name carries the user id.
fn short_dir(user_temp: Option<&Path>, uid: u32, anchor: &Path) -> (PathBuf, SocketHome) {
    let name = short_name(anchor);
    if let Some(user_temp) = user_temp {
        let dir = user_temp.join(&name);
        if dir.as_os_str().len() + SHORT_DIR_ROOM <= MAX_SOCKET_PATH {
            return (dir, SocketHome::UserTemp);
        }
    }
    (
        PathBuf::from(format!("/tmp/torchsnap-{uid}-{:08x}", short_hash(anchor))),
        SocketHome::SharedTmp,
    )
}

/// The user id a directory of ours belongs to and a peer must have: the
/// effective one, since that is the owner of what this process creates and
/// what the kernel reports for a connecting process.
/// The device and inode of the file at `path`, not following a link.
fn file_id(path: &Path) -> Option<(u64, u64)> {
    let metadata = fs::symlink_metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

fn own_uid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Where the single-instance endpoint of a profile lives. `profile_override`
/// is the value of `TORCHSNAP_PROFILE_DIR`; `data_dir` is the app's data
/// directory. Pure: [`prepare_dir`] creates the directory.
pub fn endpoint_location(
    profile_override: Option<&Path>,
    data_dir: &Path,
    uid: u32,
) -> SocketLocation {
    socket_location(profile_override, data_dir, uid, ENDPOINT_FILE, 0)
}

/// The path of [`endpoint_location`].
pub fn endpoint_path(profile_override: Option<&Path>, data_dir: &Path, uid: u32) -> PathBuf {
    endpoint_location(profile_override, data_dir, uid).path
}

/// What the control server's private directory adds to its socket path:
/// `/.control-<pid>.tmp` with a pid of up to ten digits.
pub const CONTROL_PRIVATE_DIR_RESERVE: usize = "/.control-4294967295.tmp".len();

/// Where the socket `file_name` of a profile lives. A profile override
/// always selects the short directory, because a test profile sits in a
/// temporary directory whose path is already long, and so the sockets of a
/// profile share a directory. Without one the socket lies in `data_dir`,
/// unless that path, with `reserve` bytes the caller appends below it,
/// would not fit a socket address. That second choice is made per socket,
/// so for a data directory path that fits the endpoint but not the control
/// socket the two sockets lie in different directories.
pub fn socket_location(
    profile_override: Option<&Path>,
    data_dir: &Path,
    uid: u32,
    file_name: &str,
    reserve: usize,
) -> SocketLocation {
    socket_location_in(
        user_temp_dir().as_deref(),
        profile_override,
        data_dir,
        uid,
        file_name,
        reserve,
    )
}

/// The path of [`socket_location`].
pub fn socket_path(
    profile_override: Option<&Path>,
    data_dir: &Path,
    uid: u32,
    file_name: &str,
    reserve: usize,
) -> PathBuf {
    socket_location(profile_override, data_dir, uid, file_name, reserve).path
}

/// [`socket_location`] with the user's temporary directory given.
fn socket_location_in(
    user_temp: Option<&Path>,
    profile_override: Option<&Path>,
    data_dir: &Path,
    uid: u32,
    file_name: &str,
    reserve: usize,
) -> SocketLocation {
    let (dir, home) = if let Some(profile) = profile_override {
        short_dir(user_temp, uid, profile)
    } else if data_dir.join(file_name).as_os_str().len() + reserve <= MAX_SOCKET_PATH {
        (data_dir.to_path_buf(), SocketHome::DataDir)
    } else {
        short_dir(user_temp, uid, data_dir)
    };
    SocketLocation {
        path: dir.join(file_name),
        home,
    }
}

/// Creates the directory of the control socket, under the same rules as
/// the single-instance endpoint's.
pub fn prepare_socket_dir(location: &SocketLocation) -> PlatformResult<()> {
    prepare_dir(location, own_uid())
        .map_err(|source| PlatformError::failed("ControlServer::prepare_socket", source))
}

/// The control socket of this process: in `data_dir`, or in the short
/// directory of `TORCHSNAP_PROFILE_DIR` or of a data directory that is too
/// long, with that directory created.
/// The socket file itself is the control server's to bind.
pub fn process_control_socket(data_dir: &Path) -> PlatformResult<SocketLocation> {
    let profile = std::env::var_os(PROFILE_DIR_ENV).map(PathBuf::from);
    let location = socket_location(
        profile.as_deref(),
        data_dir,
        own_uid(),
        CONTROL_FILE,
        CONTROL_PRIVATE_DIR_RESERVE,
    );
    warn_if_shared_tmp(&location);
    prepare_socket_dir(&location)?;
    Ok(location)
}

/// The shared `/tmp` is the last resort for the socket directory: another
/// account can create the name first, and the app then cannot start.
fn warn_if_shared_tmp(location: &SocketLocation) {
    if location.home == SocketHome::SharedTmp {
        log::warn!(
            "single instance: the user's temporary directory is not usable, so {} lies in the shared /tmp",
            location.path.display()
        );
    }
}

/// Refuses `dir` unless it is a real directory (not a link another user
/// could point elsewhere) of `uid` that nobody else can enter. In `/tmp`
/// the sticky bit lets only the owner rename or remove `dir`, so what this
/// finds still holds when the sockets are bound.
fn check_private_dir(dir: &Path, uid: u32) -> anyhow::Result<()> {
    let meta = fs::symlink_metadata(dir).with_context(|| format!("inspect {}", dir.display()))?;
    anyhow::ensure!(
        !meta.file_type().is_symlink(),
        "{} is a symbolic link",
        dir.display()
    );
    anyhow::ensure!(
        meta.file_type().is_dir(),
        "{} is not a directory",
        dir.display()
    );
    if meta.uid() != uid || meta.mode() & 0o077 != 0 {
        anyhow::bail!(
            "{} is not a private directory of this user (owner {}, mode {:o})",
            dir.display(),
            meta.uid(),
            meta.mode() & 0o777
        );
    }
    Ok(())
}

/// Creates the directory of an endpoint. Unless it is the data directory
/// it is created private (0700) and checked by [`check_private_dir`] when
/// it exists already.
fn prepare_dir(location: &SocketLocation, uid: u32) -> anyhow::Result<()> {
    let endpoint = &location.path;
    let dir = endpoint
        .parent()
        .with_context(|| format!("find the directory of the endpoint {}", endpoint.display()))?;
    let private = location.home != SocketHome::DataDir;
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound && private => {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .with_context(|| format!("create {}", dir.display()))?;
        }
        // The data directory has parents that may not exist yet; they
        // are the user's own, so the umask-derived mode is fine there.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()));
        }
        Err(error) => return Err(error).with_context(|| format!("create {}", dir.display())),
    }
    if private {
        check_private_dir(dir, uid)?;
    }
    Ok(())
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
    BufReader::new(stream.take(MAX_LINE)).read_line(&mut line)?;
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

pub struct MacSingleInstance {
    endpoint: PathBuf,
    /// The kind of directory the endpoint lies in.
    home: SocketHome,
    uid: u32,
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

static PROCESS_INSTANCE: OnceLock<Option<Arc<MacSingleInstance>>> = OnceLock::new();

/// The instance of this process, shared by the guard that runs before
/// GPUI and the `Platform` that `main_thread` builds later. Its endpoint
/// follows `TORCHSNAP_PROFILE_DIR`.
pub fn process_instance() -> PlatformResult<Arc<MacSingleInstance>> {
    PROCESS_INSTANCE
        .get_or_init(|| {
            let data_dir = dirs::data_dir()?.join(IDENTIFIER);
            let profile = std::env::var_os(PROFILE_DIR_ENV).map(PathBuf::from);
            let uid = own_uid();
            let endpoint = endpoint_location(profile.as_deref(), &data_dir, uid);
            warn_if_shared_tmp(&endpoint);
            Some(Arc::new(MacSingleInstance::new(
                endpoint,
                uid,
                Timing::default(),
            )))
        })
        .clone()
        .ok_or_else(|| {
            PlatformError::failed("SingleInstance::acquire", "the data directory is unknown")
        })
}

impl MacSingleInstance {
    pub fn new(endpoint: SocketLocation, uid: u32, timing: Timing) -> Self {
        Self {
            endpoint: endpoint.path,
            home: endpoint.home,
            uid,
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
        let lock_path = self.endpoint.with_extension("lock");
        let file = File::create(&lock_path)
            .with_context(|| format!("create the lock file {}", lock_path.display()))?;
        file.lock().context("lock the endpoint")?;
        Ok(file)
    }
}

impl Drop for MacSingleInstance {
    fn drop(&mut self) {
        if let Err(error) = self.release_endpoint() {
            log::debug!("single instance: {error:#}");
        }
    }
}

impl MacSingleInstance {
    fn acquire_role(&self) -> anyhow::Result<InstanceRole> {
        let location = SocketLocation {
            path: self.endpoint.clone(),
            home: self.home,
        };
        prepare_dir(&location, self.uid).context("prepare the endpoint directory")?;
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

impl SingleInstance for MacSingleInstance {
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
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::error_summary::{chain, find_source};
    use crate::log_capture::logged_during;

    /// `prepare_dir` compares against the owner of the test
    /// directories, which is the user running the tests.
    fn uid() -> u32 {
        // SAFETY: `getuid` has no preconditions and cannot fail.
        unsafe { libc::getuid() }
    }

    const UID: u32 = 501;

    /// A fresh directory under `/tmp` that only this user can enter, the
    /// way `prepare_dir` demands it. Not `std::env::temp_dir`:
    /// its path is too long for a socket.
    fn private_tmp() -> tempfile::TempDir {
        let dir = tempfile::tempdir_in("/tmp").expect("tmp is writable");
        fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).expect("owner can chmod");
        dir
    }

    fn quick() -> Timing {
        Timing {
            retry_window: Duration::from_millis(600),
            ping_wait: Duration::from_millis(150),
            poll: Duration::from_millis(10),
        }
    }

    /// A socket in a directory of the shared `/tmp` kind, which gets the
    /// private-directory check.
    fn shared(path: &Path) -> SocketLocation {
        SocketLocation {
            path: path.to_owned(),
            home: SocketHome::SharedTmp,
        }
    }

    fn instance(endpoint: &Path) -> MacSingleInstance {
        MacSingleInstance::new(shared(endpoint), uid(), quick())
    }

    fn launch(args: &[&str]) -> ForwardedLaunch {
        ForwardedLaunch {
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            cwd: PathBuf::from("/work"),
        }
    }

    /// The next delivered launch, within two seconds.
    #[expect(
        clippy::disallowed_methods,
        reason = "a test thread waits for another thread's delivery, bounded by a deadline"
    )]
    fn next(received: &mpsc::Receiver<ForwardedLaunch>) -> ForwardedLaunch {
        received
            .recv_timeout(Duration::from_secs(2))
            .expect("a launch is delivered")
    }

    fn collecting(instance: &MacSingleInstance) -> mpsc::Receiver<ForwardedLaunch> {
        let (sender, receiver) = mpsc::channel();
        let sender = Mutex::new(sender);
        instance.attach(Arc::new(move |launch| {
            sender
                .lock()
                .expect("the test owns the lock")
                .send(launch)
                .expect("the test reads");
        }));
        receiver
    }

    // ---------- endpoint location ----------

    #[test]
    fn the_endpoint_lives_in_the_data_directory() {
        let path = endpoint_path(
            None,
            Path::new("/Users/a/Library/Application Support/app.torchsnap"),
            UID,
        );
        assert_eq!(
            path,
            Path::new("/Users/a/Library/Application Support/app.torchsnap/single-instance.sock")
        );
    }

    /// A user temp directory of exactly `len` bytes, as `confstr` returns
    /// it (with a trailing slash) or without one.
    fn temp_dir_of(len: usize, trailing_slash: bool) -> PathBuf {
        let slash = usize::from(trailing_slash);
        let name = "a".repeat(len - slash - 1);
        PathBuf::from(format!("/{name}{}", if trailing_slash { "/" } else { "" }))
    }

    #[test]
    fn a_profile_override_moves_the_endpoint_below_the_users_temp_directory() {
        let profile = Path::new(
            "/private/var/folders/zz/zyxwvutsrqponmlkjihgfedcba/T/a-rather-long-test-profile-name/profile",
        );
        let path = endpoint_path(Some(profile), Path::new("/ignored"), UID);
        let user_temp = user_temp_dir().expect("macOS has a user temp directory");
        let dir = path.parent().expect("the endpoint has a directory");
        assert_eq!(dir.parent(), Some(user_temp.as_path()), "{path:?}");
        let name = dir.file_name().and_then(|n| n.to_str()).expect("a name");
        assert!(
            name.strip_prefix("ts-")
                .is_some_and(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())),
            "{name}"
        );
        assert!(path.as_os_str().len() <= MAX_SOCKET_PATH);
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("single-instance.sock")
        );
    }

    #[test]
    fn the_control_socket_and_its_private_directory_fit_below_the_real_user_temp_directory() {
        let control = socket_path(
            Some(Path::new("/p/a")),
            Path::new("/d"),
            UID,
            "control.sock",
            CONTROL_PRIVATE_DIR_RESERVE,
        );
        let user_temp = user_temp_dir().expect("macOS has a user temp directory");
        assert!(control.starts_with(&user_temp), "{control:?}");
        assert!(
            control.as_os_str().len() + CONTROL_PRIVATE_DIR_RESERVE <= MAX_SOCKET_PATH,
            "{control:?}"
        );
    }

    #[test]
    fn the_home_of_a_socket_names_where_its_directory_lies() {
        let temp = temp_dir_of(30, true);
        let data = Path::new("/Users/a/Library/Application Support/app.torchsnap");
        let long_data = PathBuf::from(format!("/Users/{}/x", "y".repeat(90)));
        let cases = [
            (
                Some(temp.as_path()),
                Some(Path::new("/p/a")),
                data,
                SocketHome::UserTemp,
            ),
            (None, Some(Path::new("/p/a")), data, SocketHome::SharedTmp),
            (Some(temp.as_path()), None, data, SocketHome::DataDir),
            (
                Some(temp.as_path()),
                None,
                long_data.as_path(),
                SocketHome::UserTemp,
            ),
        ];
        for (user_temp, profile, data_dir, expected) in cases {
            let location = socket_location_in(user_temp, profile, data_dir, UID, "control.sock", 0);
            assert_eq!(location.home, expected, "{location:?}");
        }
    }

    #[test]
    fn without_a_user_temp_directory_the_short_directory_is_in_tmp() {
        let path = socket_location_in(
            None,
            Some(Path::new("/p/a")),
            Path::new("/d"),
            UID,
            "control.sock",
            0,
        )
        .path;
        assert!(
            path.to_string_lossy().starts_with("/tmp/torchsnap-501-"),
            "{path:?}"
        );
    }

    #[test]
    fn a_user_temp_directory_of_the_largest_size_is_used_for_both_sockets() {
        for (len, slash) in [(55, true), (54, false)] {
            let temp = temp_dir_of(len, slash);
            for (file, reserve) in [
                ("single-instance.sock", 0),
                ("control.sock", CONTROL_PRIVATE_DIR_RESERVE),
            ] {
                let path = socket_location_in(
                    Some(&temp),
                    Some(Path::new("/p/a")),
                    Path::new("/d"),
                    UID,
                    file,
                    reserve,
                )
                .path;
                assert!(path.starts_with(&temp), "{len} {slash} {path:?}");
                assert!(
                    path.as_os_str().len() + reserve <= MAX_SOCKET_PATH,
                    "{path:?}"
                );
            }
        }
    }

    #[test]
    fn a_user_temp_directory_one_byte_too_long_sends_both_sockets_to_tmp() {
        for (len, slash) in [(56, true), (55, false)] {
            let temp = temp_dir_of(len, slash);
            for (file, reserve) in [
                ("single-instance.sock", 0),
                ("control.sock", CONTROL_PRIVATE_DIR_RESERVE),
            ] {
                let path = socket_location_in(
                    Some(&temp),
                    Some(Path::new("/p/a")),
                    Path::new("/d"),
                    UID,
                    file,
                    reserve,
                )
                .path;
                assert!(
                    path.to_string_lossy().starts_with("/tmp/torchsnap-501-"),
                    "{len} {slash} {path:?}"
                );
            }
        }
    }

    #[test]
    fn two_profiles_get_two_endpoints_and_one_profile_always_the_same() {
        let a = endpoint_path(Some(Path::new("/p/a")), Path::new("/d"), UID);
        let b = endpoint_path(Some(Path::new("/p/b")), Path::new("/d"), UID);
        assert_ne!(a, b);
        assert_eq!(
            a,
            endpoint_path(Some(Path::new("/p/a")), Path::new("/d"), UID)
        );
    }

    #[test]
    fn a_data_directory_too_long_for_a_socket_moves_to_the_users_temp_directory() {
        let long = PathBuf::from(format!("/Users/{}/app.torchsnap", "x".repeat(90)));
        let path = endpoint_path(None, &long, UID);
        let user_temp = user_temp_dir().expect("macOS has a user temp directory");
        assert!(path.starts_with(&user_temp), "{path:?}");
    }

    #[test]
    fn the_endpoint_never_is_the_tauri_plugins_socket() {
        for profile in [None, Some(Path::new("/p"))] {
            let path = endpoint_path(profile, Path::new("/d"), UID);
            assert_ne!(path, Path::new("/tmp/app_torchsnap_si.sock"));
        }
    }

    // ---------- sockets of other files ----------

    #[test]
    fn a_control_socket_shares_the_directory_of_the_endpoint_under_a_profile() {
        let profile = Path::new("/p/a");
        let endpoint = endpoint_path(Some(profile), Path::new("/d"), UID);

        let control = socket_path(Some(profile), Path::new("/d"), UID, "control.sock", 0);

        assert_eq!(control.parent(), endpoint.parent());
        assert_eq!(
            control.file_name().and_then(|n| n.to_str()),
            Some("control.sock")
        );
    }

    #[test]
    fn a_control_socket_lives_in_the_data_directory_when_it_fits() {
        let control = socket_path(None, Path::new("/d/app"), UID, "control.sock", 0);

        assert_eq!(control, Path::new("/d/app/control.sock"));
    }

    // The control server binds inside a private directory next to the
    // socket and renames it, so the path it must fit is longer than the
    // socket's own.
    #[test]
    fn the_reserve_counts_against_the_socket_path_limit() {
        let data_dir = PathBuf::from(format!("/Users/{}", "x".repeat(70)));
        assert!(data_dir.join("control.sock").as_os_str().len() <= MAX_SOCKET_PATH);

        let without = socket_path(None, &data_dir, UID, "control.sock", 0);
        let with = socket_path(
            None,
            &data_dir,
            UID,
            "control.sock",
            CONTROL_PRIVATE_DIR_RESERVE,
        );

        assert_eq!(without, data_dir.join("control.sock"));
        let user_temp = user_temp_dir().expect("macOS has a user temp directory");
        assert!(with.starts_with(&user_temp), "{with:?}");
    }

    #[test]
    fn preparing_a_socket_directory_names_the_operation_that_failed() {
        let open_dir = private_tmp();
        std::fs::set_permissions(open_dir.path(), Permissions::from_mode(0o755))
            .expect("the test owns the directory");

        let error = prepare_socket_dir(&shared(&open_dir.path().join("control.sock")))
            .expect_err("a directory others can enter is refused");

        assert!(
            matches!(
                error,
                PlatformError::Failed {
                    operation: "ControlServer::prepare_socket",
                    ..
                }
            ),
            "{error}"
        );
    }

    // ---------- protocol ----------

    #[test]
    fn the_first_process_is_primary_and_the_second_secondary() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let first = instance(&endpoint);
        let second = instance(&endpoint);

        assert_eq!(
            first.acquire().expect("first acquires"),
            InstanceRole::Primary
        );
        assert_eq!(
            second.acquire().expect("second acquires"),
            InstanceRole::Secondary
        );
    }

    #[test]
    fn release_removes_the_endpoint_so_the_next_start_is_primary_at_once() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("primary acquires");
        assert!(endpoint.exists());

        primary.release().expect("releases");
        primary.release().expect("a second release does nothing");

        assert!(!endpoint.exists());
        let next = instance(&endpoint);
        assert_eq!(next.acquire().expect("acquires"), InstanceRole::Primary);
    }

    #[test]
    fn a_forwarded_launch_reaches_the_primarys_sink_with_args_and_cwd() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("primary acquires");
        let received = collecting(&primary);

        let second = instance(&endpoint);
        second
            .forward(&launch(&["a.tgz", "b.tgz"]))
            .expect("forwards");

        let got = next(&received);
        assert_eq!(got, launch(&["a.tgz", "b.tgz"]));
    }

    #[test]
    fn launches_before_the_sink_attaches_are_delivered_in_order_on_attach() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("primary acquires");

        let second = instance(&endpoint);
        second.forward(&launch(&["one"])).expect("forwards");
        second.forward(&launch(&["two"])).expect("forwards");
        let received = collecting(&primary);

        assert_eq!(received.try_recv().expect("buffered"), launch(&["one"]));
        assert_eq!(received.try_recv().expect("buffered"), launch(&["two"]));
    }

    #[test]
    fn a_stale_socket_file_is_taken_over() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        // A socket file nobody listens on, as a killed process leaves it.
        drop(UnixListener::bind(&endpoint).expect("binds"));
        assert!(endpoint.exists());

        let fresh = instance(&endpoint);
        assert_eq!(fresh.acquire().expect("takes over"), InstanceRole::Primary);
        let second = instance(&endpoint);
        assert_eq!(
            second.acquire().expect("sees the new primary"),
            InstanceRole::Secondary
        );
    }

    #[test]
    fn a_predecessor_that_never_answers_is_taken_over_after_the_retry_window() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        // The fake predecessor listens and accepts nothing, like a
        // wedged process.
        let predecessor = UnixListener::bind(&endpoint).expect("binds");

        let started = Instant::now();
        let fresh = instance(&endpoint);
        assert_eq!(fresh.acquire().expect("takes over"), InstanceRole::Primary);
        assert!(started.elapsed() >= quick().retry_window);
        drop(predecessor);
    }

    #[test]
    fn a_predecessor_that_answers_late_is_waited_for() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let predecessor = UnixListener::bind(&endpoint).expect("binds");
        // Answers the second ping only: the first one times out while the
        // predecessor is "busy".
        let answerer = thread::spawn(move || {
            let (first, _) = predecessor.accept().expect("first ping");
            let (mut second, _) = predecessor.accept().expect("second ping");
            drop(first);
            read_line(&second).expect("reads the ping");
            second.write_all(b"ok\n").expect("answers");
        });

        let second = instance(&endpoint);
        assert_eq!(second.acquire().expect("waits"), InstanceRole::Secondary);
        answerer.join().expect("answerer finishes");
    }

    #[test]
    fn a_bind_failure_is_an_error_not_a_second_instance() {
        let dir = private_tmp();
        // Longer than `sun_path`, so `bind` refuses it.
        let endpoint = dir.path().join("s".repeat(120));
        let error = instance(&endpoint).acquire().expect_err("cannot bind");
        assert!(
            matches!(
                error,
                PlatformError::Failed {
                    operation: "SingleInstance::acquire",
                    ..
                }
            ),
            "{error}"
        );
        assert!(
            find_source::<io::Error>(&error).is_some(),
            "the OS error is a source: {}",
            chain(&error)
        );
        assert!(
            chain(&error).contains("bind"),
            "the step is named: {}",
            chain(&error)
        );
    }

    #[test]
    fn a_directory_that_cannot_be_created_keeps_the_os_error_as_its_source() {
        let dir = private_tmp();
        let file = dir.path().join("a-file");
        fs::write(&file, "not a directory").expect("writes");

        let error = prepare_socket_dir(&shared(&file.join("below").join("control.sock")))
            .expect_err("a file cannot hold a directory");

        assert!(
            find_source::<io::Error>(&error).is_some(),
            "{}",
            chain(&error)
        );
        assert!(chain(&error).contains("create"), "{}", chain(&error));
    }

    #[test]
    fn a_lock_file_that_cannot_be_created_keeps_the_os_error_as_its_source() {
        let dir = private_tmp();
        // A directory sits where the lock file belongs, so creating the
        // file fails after the endpoint's directory is fine.
        fs::create_dir(dir.path().join("si.lock")).expect("creates");

        let error = instance(&dir.path().join("si.sock"))
            .acquire()
            .expect_err("a directory is not a lock file");

        assert!(
            find_source::<io::Error>(&error).is_some(),
            "{}",
            chain(&error)
        );
        assert!(chain(&error).contains("lock file"), "{}", chain(&error));
    }

    #[test]
    fn forwarding_without_a_primary_fails_after_the_retry_window() {
        let dir = private_tmp();
        let started = Instant::now();
        let error = instance(&dir.path().join("none.sock"))
            .forward(&launch(&["x"]))
            .expect_err("nobody listens");
        assert!(started.elapsed() >= quick().retry_window);
        assert!(matches!(
            error,
            PlatformError::Failed {
                operation: "SingleInstance::forward",
                ..
            }
        ));
        assert!(
            find_source::<io::Error>(&error).is_some(),
            "the OS error is a source: {}",
            chain(&error)
        );
    }

    #[test]
    fn a_primary_that_replies_nonsense_is_named_in_the_error() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let listener = UnixListener::bind(&endpoint).expect("binds");
        let primary = thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accepts");
            read_line(&stream).expect("reads the request");
            (&stream).write_all(b"huh\n").expect("answers");
        });

        let error = instance(&endpoint)
            .forward(&launch(&["x"]))
            .expect_err("the reply is not ok");
        primary.join().expect("primary finishes");

        assert!(
            chain(&error).contains("the primary replied \"huh\""),
            "{}",
            chain(&error)
        );
    }

    #[test]
    fn dropping_the_primary_removes_its_endpoint() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        assert!(endpoint.exists());
        drop(primary);
        assert!(!endpoint.exists());
    }

    /// What a successor does that found the primary silent: it removes
    /// the socket file and binds its own at the same path. The listener
    /// does not block, so the test can ask whether anyone connected.
    fn take_over(endpoint: &Path) -> UnixListener {
        fs::remove_file(endpoint).expect("the successor removes the old file");
        let listener = UnixListener::bind(endpoint).expect("the successor binds its own");
        listener
            .set_nonblocking(true)
            .expect("the listener can stop blocking");
        listener
    }

    /// The successor's socket is still at the path and nobody connected
    /// to it.
    fn assert_untouched(endpoint: &Path, successor: &UnixListener, id: Option<(u64, u64)>) {
        assert!(endpoint.exists(), "the successor's endpoint was removed");
        assert_eq!(file_id(endpoint), id, "the endpoint is another file");
        let accepted = successor.accept();
        assert!(
            matches!(&accepted, Err(error) if error.kind() == io::ErrorKind::WouldBlock),
            "the successor got a connection: {accepted:?}"
        );
    }

    #[test]
    fn release_leaves_the_endpoint_of_a_successor_that_took_the_path_over() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        let successor = take_over(&endpoint);
        let id = file_id(&endpoint);

        primary.release().expect("releases");

        assert_untouched(&endpoint, &successor, id);
    }

    #[test]
    fn dropping_a_primary_leaves_the_endpoint_of_a_successor_that_took_the_path_over() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        let successor = take_over(&endpoint);
        let id = file_id(&endpoint);

        drop(primary);

        assert_untouched(&endpoint, &successor, id);
    }

    #[test]
    fn the_endpoint_is_private_to_the_user() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        let mode = fs::metadata(&endpoint).expect("exists").mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn a_tmp_directory_another_user_could_enter_is_refused() {
        let dir = private_tmp();
        let open = dir.path().join("open");
        fs::create_dir(&open).expect("creates");
        fs::set_permissions(&open, Permissions::from_mode(0o755)).expect("chmod");
        // The tempdir lives under /tmp, so the check applies.
        let error = prepare_dir(&shared(&open.join("si.sock")), uid()).expect_err("refused");
        assert!(
            format!("{error:#}").contains("not a private directory"),
            "{error:#}"
        );
    }

    #[test]
    fn a_symlink_to_a_private_directory_is_refused() {
        let dir = private_tmp();
        let target = dir.path().join("target");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&target)
            .expect("creates");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).expect("links");

        let error = prepare_dir(&shared(&link.join("si.sock")), uid()).expect_err("refused");

        assert!(format!("{error:#}").contains("symbolic link"), "{error:#}");
    }

    #[test]
    fn a_removed_short_directory_with_a_missing_parent_is_recreated_private() {
        let dir = private_tmp();
        let endpoint = dir.path().join("outer").join("inner").join("si.sock");

        prepare_dir(&shared(&endpoint), uid()).expect("creates the chain");

        for created in [dir.path().join("outer"), dir.path().join("outer/inner")] {
            let mode = fs::metadata(&created).expect("exists").mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", created.display());
        }
    }

    #[test]
    fn a_directory_of_the_user_temp_kind_is_checked_wherever_it_lies() {
        let anywhere = tempfile::tempdir().expect("temp dir");
        let open = anywhere.path().join("open");
        fs::create_dir(&open).expect("creates");
        fs::set_permissions(&open, Permissions::from_mode(0o755)).expect("chmod");
        let location = SocketLocation {
            path: open.join("si.sock"),
            home: SocketHome::UserTemp,
        };

        let error = prepare_dir(&location, uid()).expect_err("refused");

        assert!(
            format!("{error:#}").contains("not a private directory"),
            "{error:#}"
        );
    }

    #[test]
    fn a_data_directory_is_not_held_to_the_private_rules() {
        let dir = private_tmp();
        let target = dir.path().join("volume");
        fs::create_dir(&target).expect("creates");
        fs::set_permissions(&target, Permissions::from_mode(0o755)).expect("chmod");
        let link = dir.path().join("app.torchsnap");
        std::os::unix::fs::symlink(&target, &link).expect("links");
        let location = SocketLocation {
            path: link.join("si.sock"),
            home: SocketHome::DataDir,
        };

        prepare_dir(&location, uid()).expect("a linked, open data directory is the user's own");
    }

    #[test]
    fn a_temp_directory_nobody_else_can_replace_is_trusted() {
        let dir = private_tmp();
        let euid = uid();
        let open = dir.path().join("open");
        fs::create_dir(&open).expect("creates");
        fs::set_permissions(&open, Permissions::from_mode(0o755)).expect("chmod");

        assert_eq!(
            trusted_temp_dir(dir.path(), euid),
            Some(dir.path().to_path_buf())
        );
        assert_eq!(trusted_temp_dir(&open, euid), Some(open.clone()));
    }

    #[test]
    fn a_temp_directory_that_others_can_write_a_link_or_a_stranger_is_not_trusted() {
        let dir = private_tmp();
        let euid = uid();
        let writable = dir.path().join("writable");
        fs::create_dir(&writable).expect("creates");
        fs::set_permissions(&writable, Permissions::from_mode(0o777)).expect("chmod");
        let group_writable = dir.path().join("group");
        fs::create_dir(&group_writable).expect("creates");
        fs::set_permissions(&group_writable, Permissions::from_mode(0o770)).expect("chmod");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path(), &link).expect("links");
        let file = dir.path().join("file");
        fs::write(&file, b"").expect("writes");

        for (what, path, owner) in [
            ("world writable", writable.as_path(), euid),
            ("group writable", group_writable.as_path(), euid),
            ("symbolic link", link.as_path(), euid),
            ("regular file", file.as_path(), euid),
            ("missing", &dir.path().join("missing"), euid),
            ("another user's", dir.path(), euid.wrapping_add(1)),
        ] {
            assert_eq!(trusted_temp_dir(path, owner), None, "{what}");
        }
    }

    #[test]
    fn a_regular_file_at_the_directory_name_is_refused() {
        let dir = private_tmp();
        let file = dir.path().join("ts-file");
        fs::write(&file, b"").expect("writes");
        fs::set_permissions(&file, Permissions::from_mode(0o600)).expect("chmod");

        let error = check_private_dir(&file, uid()).expect_err("refused");

        assert!(
            format!("{error:#}").contains("not a directory"),
            "{error:#}"
        );
    }

    #[test]
    fn a_directory_of_another_user_is_refused() {
        let dir = private_tmp();

        let error = check_private_dir(dir.path(), uid().wrapping_add(1)).expect_err("refused");

        assert!(
            format!("{error:#}").contains("not a private directory"),
            "{error:#}"
        );
    }

    #[test]
    fn a_socket_directory_that_is_gone_is_made_private_again() {
        let dir = private_tmp();
        let socket = dir.path().join("short").join("control.sock");

        prepare_socket_dir(&shared(&socket)).expect("creates the directory");

        let mode = fs::metadata(socket.parent().expect("has a parent"))
            .expect("exists")
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn the_shared_tmp_fallback_is_logged_as_a_warning() {
        let tmp = SocketLocation {
            path: PathBuf::from("/tmp/torchsnap-501-0123abcd/control.sock"),
            home: SocketHome::SharedTmp,
        };

        let records = logged_during(|| warn_if_shared_tmp(&tmp));

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, log::Level::Warn);
        assert!(records[0].message.contains("/tmp/torchsnap-501-0123abcd"));
    }

    #[test]
    fn a_user_temp_or_data_directory_logs_nothing() {
        for home in [SocketHome::UserTemp, SocketHome::DataDir] {
            let location = SocketLocation {
                path: PathBuf::from("/somewhere/control.sock"),
                home,
            };

            let records = logged_during(|| warn_if_shared_tmp(&location));

            assert!(records.is_empty(), "{home:?} {records:?}");
        }
    }

    // ---------- peer check ----------

    fn euid() -> u32 {
        // SAFETY: `geteuid` has no preconditions and cannot fail.
        unsafe { libc::geteuid() }
    }

    #[test]
    fn a_primary_of_another_user_gets_no_request() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let listener = UnixListener::bind(&endpoint).expect("binds");

        let error = exchange(
            &endpoint,
            &Request::Ping,
            Duration::from_millis(500),
            euid().wrapping_add(1),
        )
        .expect_err("a primary of another user is refused");

        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        let (accepted, _) = listener
            .accept()
            .expect("the connection waits in the backlog");
        assert_eq!(
            read_line(&accepted).expect("reads"),
            "",
            "the request was sent"
        );
    }

    #[test]
    fn forwarding_to_a_primary_of_another_user_names_both_users() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        let (sink, received) = mpsc::channel();
        primary.attach(Arc::new(move |launch| {
            sink.send(launch).expect("the test listens");
        }));
        let mut second = instance(&endpoint);
        second.owner = euid().wrapping_add(1);

        let error = second
            .forward_launch(&launch(&["--open"]))
            .expect_err("the primary is of another user");

        let message = format!("{error:#}");
        let expected = format!(
            "the primary runs as user {}, this process as {}",
            euid(),
            euid().wrapping_add(1)
        );
        assert!(message.contains(&expected), "{message}");
        assert!(
            received.try_recv().is_err(),
            "the launch reached the primary"
        );
    }

    #[test]
    fn a_primary_of_another_user_is_taken_over_on_the_probe_path_after_the_retry_window() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        let mut second = instance(&endpoint);
        second.owner = euid().wrapping_add(1);

        // The probe cannot talk to a socket of another user, so it counts
        // as silent and the retry window ends in a takeover.
        let role = second.acquire().expect("acquires after the window");

        assert!(matches!(role, InstanceRole::Primary));
    }

    #[test]
    fn a_primary_of_the_same_user_is_served() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");

        let reply = exchange(
            &endpoint,
            &Request::Ping,
            Duration::from_millis(500),
            euid(),
        )
        .expect("the primary answers");

        assert_eq!(reply, REPLY_OK);
    }

    #[test]
    fn a_peer_of_the_primarys_own_user_is_admitted() {
        check_peer(Ok(UID), UID).expect("the primary's own user is admitted");
    }

    #[test]
    fn a_peer_of_another_user_is_refused_and_both_uids_are_named() {
        let reason = check_peer(Ok(0), UID)
            .expect_err("another user is refused")
            .to_string();

        assert!(reason.contains(" 0 "), "{reason}");
        assert!(reason.contains("501"), "{reason}");
    }

    #[test]
    fn a_peer_whose_credentials_cannot_be_read_is_refused() {
        let reason = check_peer(Err(io::Error::other("no credentials")), UID)
            .expect_err("unknown peer is refused");

        assert!(reason.downcast_ref::<io::Error>().is_some(), "{reason:#}");
        assert!(
            format!("{reason:#}").contains("no credentials"),
            "{reason:#}"
        );
    }

    #[test]
    fn the_peer_uid_is_the_effective_uid_of_the_connecting_process() {
        let dir = private_tmp();
        let endpoint = dir.path().join("peer.sock");
        let listener = UnixListener::bind(&endpoint).expect("binds");
        let _client = UnixStream::connect(&endpoint).expect("connects");
        let (server_side, _) = listener.accept().expect("accepts");

        assert_eq!(peer_uid(&server_side).expect("credentials"), euid());
    }

    // The test process cannot connect as another user, so the primary is
    // told to serve a uid that is not the test's.
    #[test]
    fn a_connection_from_another_user_is_closed_without_reading_a_request() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let mut primary = instance(&endpoint);
        primary.owner = euid().wrapping_add(1);
        primary.acquire().expect("primary acquires");
        let received = collecting(&primary);

        instance(&endpoint)
            .forward(&launch(&["refused"]))
            .expect_err("the primary does not answer");

        assert!(received.try_recv().is_err(), "a launch was delivered");
    }

    #[test]
    fn garbage_on_the_socket_does_not_stop_the_primary() {
        let dir = private_tmp();
        let endpoint = dir.path().join("si.sock");
        let primary = instance(&endpoint);
        primary.acquire().expect("acquires");
        let received = collecting(&primary);

        let mut stream = UnixStream::connect(&endpoint).expect("connects");
        stream.write_all(b"not json\n").expect("writes");
        drop(stream);
        instance(&endpoint)
            .forward(&launch(&["still-works"]))
            .expect("forwards");

        assert_eq!(next(&received), launch(&["still-works"]));
    }
}
