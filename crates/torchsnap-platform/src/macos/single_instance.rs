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
const MAX_SOCKET_PATH_BYTES: usize = 103;
const PROFILE_DIR_ENV: &str = "TORCHSNAP_PROFILE_DIR";
/// A request or its reply is one short line. The cap stops a stray
/// client from making the primary buffer without end.
const MAX_LINE_BYTES: u64 = 1024 * 1024;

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
        if dir.as_os_str().len() + SHORT_DIR_ROOM <= MAX_SOCKET_PATH_BYTES {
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
    } else if data_dir.join(file_name).as_os_str().len() + reserve <= MAX_SOCKET_PATH_BYTES {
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
#[path = "single_instance_tests.rs"]
mod tests;
