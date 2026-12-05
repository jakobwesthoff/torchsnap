// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Control API — Unix Domain Socket JSON-RPC 2.0 Server
//
// Allows external processes to drive the launcher over a
// local Unix socket. The protocol is JSON-RPC 2.0 over
// newline-delimited JSON (one request per line, one response
// per line).
//
// The server is gated by the `controlChannel.enabled` setting
// and starts/stops reactively when the setting changes.
//
// The server knows nothing about windows. Every method
// is answered by a `ControlHost` (`host.rs`), which the embedding
// program implements over its launcher.
// =========================================================

pub mod handler;
mod handlers;
pub mod host;
pub mod snapshot;
#[cfg(any(not(unix), test))]
mod unsupported;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
#[cfg(unix)]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
#[cfg(unix)]
use tokio::sync::watch as tokio_watch;

use handler::HandlerRegistry;
pub use host::ControlHost;
#[cfg(not(unix))]
use unsupported::ControlServer;

use crate::settings::SettingsStore;
use crate::settings::notifier::{SettingsNotifier, SettingsWatch};

// =========================================================
// ControlServer
// =========================================================

/// Locks `mutex` even when a panic under it poisoned it. The stop paths run
/// at quit, on the main thread, after the server's task may have panicked
/// holding the lock; they must still stop what is left, not panic as well.
fn lock_ignoring_poison<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How often a running server checks that its socket file is still there.
#[cfg(unix)]
const RECHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

/// Which file a socket path named when a server bound it. The path alone
/// cannot tell the server's own socket from one another process bound
/// there since.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SocketId {
    device: u64,
    inode: u64,
}

#[cfg(unix)]
impl SocketId {
    fn of(path: &std::path::Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;

        let metadata = std::fs::symlink_metadata(path).ok()?;
        Some(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
}

/// Removes the socket file at `path` when it is still the one `id`
/// names. A predecessor that quits after its successor took the path over
/// must not delete the successor's socket. Returns whether it removed
/// the file.
#[cfg(unix)]
fn remove_socket_if(path: &std::path::Path, id: SocketId) -> bool {
    SocketId::of(path) == Some(id) && std::fs::remove_file(path).is_ok()
}

/// Binds `path`, replacing whatever socket file lies there. The single
/// instance guard has already decided that this process is the primary,
/// so a socket file that is still there belongs to a predecessor that is
/// on its way out, as when an update restarts the app, or is a leftover of
/// a crash.
///
/// The file's presence alone decides the log line. A connect to ask the
/// predecessor would block on Linux when its accept queue is full, and the
/// reactor calls this under the lock that quit waits for.
#[cfg(unix)]
fn bind_over(path: &std::path::Path) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    if SocketId::of(path).is_some() {
        log::info!(
            "control: a socket file is at {}, taking it over",
            path.display()
        );
    }
    bind_over_with(path, |private, path| std::fs::hard_link(private, path))
}

/// [`bind_over`] without the log line, with the link step given.
///
/// The previous owner's own check for a missing socket file can bind the
/// path between our removal of it and our link, which then fails with
/// `AlreadyExists`. This process is the newer instance, so it removes that
/// socket and binds once more. A second collision is reported.
#[cfg(unix)]
fn bind_over_with(
    path: &std::path::Path,
    mut link: impl FnMut(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    crate::best_effort::remove_file(path);
    sweep_stale_private_dirs(path, own_uid(), process_runs);
    match bind_restricted_with(path, restrict_to_owner, &mut link) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            log::info!(
                "control: {} was bound again during the takeover, replacing it once more",
                path.display()
            );
            crate::best_effort::remove_file(path);
            bind_restricted_with(path, restrict_to_owner, &mut link)
        }
        other => other,
    }
}

/// Binds `path` again after its file went missing. Unlike `bind_over` it
/// removes nothing: a socket that appeared at the path since the caller
/// looked belongs to a process that took over, and this fails with
/// `AlreadyExists` instead of replacing it.
#[cfg(unix)]
fn rebind(path: &std::path::Path) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    bind_restricted(path, restrict_to_owner)
}

/// What the accept loop serves its connections with, and whom.
#[cfg(unix)]
struct Service {
    registry: Arc<HandlerRegistry>,
    host: Arc<dyn ControlHost>,
    /// The effective uid a peer must have to be served.
    owner: u32,
}

#[cfg(unix)]
struct ControlServer {
    registry: Arc<HandlerRegistry>,
    recheck: std::time::Duration,
    shutdown_tx: Option<tokio_watch::Sender<bool>>,
    /// The socket file the accept loop currently serves. The loop replaces
    /// it when it binds again.
    bound: Arc<std::sync::Mutex<Option<(PathBuf, SocketId)>>>,
    /// The effective uid a peer must have to be served.
    owner: u32,
}

#[cfg(unix)]
impl ControlServer {
    fn new(registry: Arc<HandlerRegistry>) -> Self {
        Self::with_recheck(registry, RECHECK_INTERVAL)
    }

    fn with_recheck(registry: Arc<HandlerRegistry>, recheck: std::time::Duration) -> Self {
        Self {
            registry,
            recheck,
            shutdown_tx: None,
            bound: Arc::default(),
            owner: own_uid(),
        }
    }

    /// Binds the host's socket and serves it until `stop`. A failure to
    /// bind leaves the server stopped.
    fn start(&mut self, host: &Arc<dyn ControlHost>) -> std::io::Result<()> {
        let path = host.socket_path();
        host.prepare_socket_dir()?;
        let (listener, id) = bind_over(&path)?;

        let (shutdown_tx, shutdown_rx) = tokio_watch::channel(false);
        self.shutdown_tx = Some(shutdown_tx);
        *self.bound.lock().expect("not poisoned") = Some((path.clone(), id));

        crate::runtime::spawn(serve(
            listener,
            path,
            Service {
                registry: Arc::clone(&self.registry),
                host: Arc::clone(host),
                owner: self.owner,
            },
            Arc::clone(&self.bound),
            self.recheck,
            shutdown_rx,
        ));
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            crate::best_effort::discard(tx.send(true), "the receiver may be gone");
        }
        if let Some((path, id)) = lock_ignoring_poison(&self.bound).take() {
            remove_socket_if(&path, id);
        }
    }
}

/// The accept loop. It also checks every `recheck` that its socket file
/// exists: a predecessor that quits late can unlink the path after this
/// process bound it, and nothing could connect then. A file that is there
/// but is not ours was bound by a process that took over, and stays.
///
/// A connection whose peer is not `service.owner` is closed before
/// anything is read from it.
#[cfg(unix)]
async fn serve(
    mut listener: tokio::net::UnixListener,
    path: PathBuf,
    service: Service,
    bound: Arc<std::sync::Mutex<Option<(PathBuf, SocketId)>>>,
    recheck: std::time::Duration,
    mut shutdown_rx: tokio_watch::Receiver<bool>,
) {
    let mut ticks = tokio::time::interval(recheck);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        // `stop` signals shutdown and then removes the socket file. When the
        // tick and the shutdown are both ready, picking the tick would see
        // the missing file and bind it again after the stop, so the
        // shutdown is polled first.
        tokio::select! {
            biased;
            _ = shutdown_rx.changed() => {
                break;
            }
            result = listener.accept() => {
                match result {
                    Ok((stream, _addr)) => {
                        let peer = stream.peer_cred().map(|cred| cred.uid());
                        if let Err(reason) = check_peer(peer, service.owner) {
                            log::warn!("control: refused a connection, {reason}");
                            continue;
                        }
                        let registry = Arc::clone(&service.registry);
                        let host = Arc::clone(&service.host);
                        tokio::spawn(async move {
                            handle_connection(stream, registry, host).await;
                        });
                    }
                    Err(e) => {
                        log::warn!("control: accept error: {e}");
                    }
                }
            }
            _ = ticks.tick() => {
                // The lock is held from the check to the new entry, so a
                // `stop` that comes meanwhile waits for the rebind and then
                // removes the socket it bound. Nothing joins this task at
                // quit: once `stop` has returned, no file may appear. An
                // empty entry means `stop` came first.
                let mut guard = bound.lock().expect("not poisoned");
                let Some(entry) = guard.as_mut() else {
                    continue;
                };
                if std::fs::symlink_metadata(&path).is_ok() {
                    continue;
                }
                log::warn!("control: {} is gone, binding it again", path.display());
                // Whoever removed the socket may have removed or replaced
                // its directory too.
                if let Err(e) = service.host.prepare_socket_dir() {
                    log::error!("control: cannot prepare the directory of {}: {e}", path.display());
                    continue;
                }
                match rebind(&path) {
                    Ok((rebound, id)) => {
                        listener = rebound;
                        entry.1 = id;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => log::info!(
                        "control: another process bound {} first, leaving it",
                        path.display()
                    ),
                    Err(e) => log::error!("control: cannot bind {} again: {e}", path.display()),
                }
            }
        }
    }

    // `stop` has taken the entry out by now in the normal case; this
    // covers a server dropped without it.
    if let Some((path, id)) = bound.lock().expect("not poisoned").take() {
        remove_socket_if(&path, id);
    }
}

// =========================================================
// Peer check
// =========================================================

/// The effective uid of this process, the only user the server serves.
#[cfg(unix)]
fn own_uid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Decides whether a peer whose effective uid is `peer` may talk to a
/// server that serves `owner`. A peer whose credentials cannot be read is
/// refused. The error is the reason to log.
///
/// The socket's 0600 mode already keeps other users out on both kernels,
/// but an inheritable ACL entry on a parent directory survives the chmod
/// on macOS. The peer's uid is checked by the kernel, so it holds then
/// too.
#[cfg(unix)]
fn check_peer(peer: std::io::Result<u32>, owner: u32) -> Result<(), String> {
    match peer {
        Ok(uid) if uid == owner => Ok(()),
        Ok(uid) => Err(format!("its user {uid} is not the server's user {owner}")),
        Err(e) => Err(format!("its credentials cannot be read: {e}")),
    }
}

// =========================================================
// Connection handling
// =========================================================

/// Longest request line the server reads, without its newline.
#[cfg(unix)]
const MAX_REQUEST_BYTES: usize = 1024 * 1024;

/// One request line read from a client.
#[derive(Debug, PartialEq)]
#[cfg(unix)]
enum RequestLine {
    Line(String),
    Eof,
    /// The client sent more than `MAX_REQUEST_BYTES` without a
    /// newline. The rest of the stream is not read.
    TooLong,
}

/// Read the next newline-terminated request, buffering at most
/// `MAX_REQUEST_BYTES` plus its newline. Invalid UTF-8 is an
/// `InvalidData` error.
#[cfg(unix)]
async fn read_request_line<R>(reader: &mut R) -> std::io::Result<RequestLine>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    use tokio::io::AsyncReadExt as _;

    let mut bytes = Vec::new();
    let limit = MAX_REQUEST_BYTES as u64 + 1;
    let read = reader.take(limit).read_until(b'\n', &mut bytes).await?;
    if read == 0 {
        return Ok(RequestLine::Eof);
    }
    if bytes.len() > MAX_REQUEST_BYTES && bytes.last() != Some(&b'\n') {
        return Ok(RequestLine::TooLong);
    }
    String::from_utf8(bytes)
        .map(RequestLine::Line)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Handle a single client connection. Reads newline-delimited
/// JSON-RPC requests, dispatches to the handler registry, and
/// writes newline-delimited JSON-RPC responses.
#[cfg(unix)]
async fn handle_connection(
    stream: tokio::net::UnixStream,
    registry: Arc<HandlerRegistry>,
    host: Arc<dyn ControlHost>,
) {
    let (reader, mut writer) = stream.into_split();
    let mut reader = tokio::io::BufReader::new(reader);

    loop {
        match read_request_line(&mut reader).await {
            Ok(RequestLine::Eof) => break, // client disconnected
            Ok(RequestLine::TooLong) => {
                // The request has no readable id, so the error goes out
                // with a null id, and the connection closes since the
                // rest of the stream has no known request boundary.
                let response = json_rpc_error(
                    Value::Null,
                    -32600,
                    &format!("Invalid request: longer than {MAX_REQUEST_BYTES} bytes"),
                );
                let mut response_bytes =
                    serde_json::to_vec(&response).expect("a `serde_json::Value` always serializes");
                response_bytes.push(b'\n');
                crate::best_effort::discard(
                    writer.write_all(&response_bytes).await,
                    "a client that went away needs no reply",
                );
                break;
            }
            Ok(RequestLine::Line(line)) => {
                // Handlers are synchronous and may block: on the main
                // thread (`on_main_thread`) or while waiting for an
                // answer. On the blocking pool such a wait holds none of
                // the runtime's workers, which async commands such as the
                // launcher's search run on (ADR 69).
                let registry = Arc::clone(&registry);
                let host = Arc::clone(&host);
                let dispatched = crate::runtime::spawn_blocking(move || {
                    process_request(&line, &registry, host.as_ref())
                })
                .await;
                // A handler that panicked ends the connection without a
                // response, as the panic did when it ran on this task.
                let Ok(response) = dispatched else {
                    break;
                };
                let mut response_bytes =
                    serde_json::to_vec(&response).expect("a `serde_json::Value` always serializes");
                response_bytes.push(b'\n');
                if writer.write_all(&response_bytes).await.is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}

// =========================================================
// JSON-RPC 2.0 dispatch
// =========================================================

/// Parse a JSON-RPC 2.0 request, dispatch to the matching
/// handler, and build the response envelope.
#[cfg(unix)]
fn process_request(line: &str, registry: &HandlerRegistry, host: &dyn ControlHost) -> Value {
    // 1. Parse JSON
    let parsed: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return json_rpc_error(Value::Null, -32700, "Parse error"),
    };

    // 2. Validate JSON-RPC envelope
    let id = parsed.get("id").cloned().unwrap_or(Value::Null);
    let method = match parsed.get("method").and_then(|m| m.as_str()) {
        Some(m) => m,
        None => return json_rpc_error(id, -32600, "Invalid request: missing 'method'"),
    };

    // 3. Extract params (default to null if omitted)
    let params = parsed.get("params").cloned().unwrap_or(Value::Null);

    // 4. Look up handler. A method the registry does not know may still
    //    be one the host adds itself.
    let outcome = match registry.get(method) {
        Some(handler) => handler.handle(params, host),
        None => match host.command(method, &params) {
            Some(outcome) => outcome,
            None => return json_rpc_error(id, -32601, &format!("Method not found: {method}")),
        },
    };

    // 5. Build the response
    match outcome {
        Ok(result) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }),
        Err(e) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": e.to_json_rpc_error(),
        }),
    }
}

#[cfg(unix)]
fn json_rpc_error(id: Value, code: i64, message: &str) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

// =========================================================
// Socket permissions
// =========================================================

/// Open the control socket at `path` so that its mode, not the umask,
/// decides who can connect.
///
/// The socket is bound inside a private 0700 directory next to `path`,
/// given its final mode there by `restrict`, and only then linked to
/// `path`. Other users cannot reach it inside the directory, and the
/// link makes it reachable only once it has its final mode. The
/// directory is removed afterwards, also when a step fails; the link is
/// the last step, so a failure leaves `path` as it was.
///
/// The final step is a hard link and not a rename because `link(2)` fails
/// with `AlreadyExists` when something is at `path`, where `rename(2)`
/// would silently replace a socket another process bound there in the
/// meantime. A caller that wants to replace a file removes it first.
///
/// Returns the listener and the identity of the socket file it bound.
#[cfg(unix)]
fn bind_restricted(
    path: &std::path::Path,
    restrict: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    bind_restricted_with(path, restrict, |private, path| {
        std::fs::hard_link(private, path)
    })
}

/// [`bind_restricted`] with the final link step given, so a test can run
/// code between the link and whatever follows it.
#[cfg(unix)]
fn bind_restricted_with(
    path: &std::path::Path,
    restrict: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
    link: impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    let private_dir = private_dir(path);
    // A run that crashed under the same pid may have left it behind.
    crate::best_effort::remove_dir_all(&private_dir);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&private_dir)?;
    let result = bind_and_move(&private_dir.join("control.sock"), path, restrict, link);
    crate::best_effort::remove_dir_all(&private_dir);
    result
}

#[cfg(unix)]
fn bind_and_move(
    private: &std::path::Path,
    path: &std::path::Path,
    restrict: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
    link: impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    let listener = tokio::net::UnixListener::bind(private)?;
    restrict(private)?;
    // The link shares the file's device and inode. Read here, the id is
    // ours: once the file is at `path`, another process may replace it, and
    // an id read from the path would then name its socket.
    let id = SocketId::of(private)
        .ok_or_else(|| std::io::Error::other("the socket file is gone right after it was bound"))?;
    link(private, path)?;
    Ok((listener, id))
}

/// The private directory `bind_restricted` creates the socket in. The
/// pid keeps it apart from another running instance's.
#[cfg(unix)]
fn private_dir(path: &std::path::Path) -> PathBuf {
    path.with_file_name(format!(".control-{}.tmp", std::process::id()))
}

/// Removes the private directories that runs under other pids left next to
/// `path`, so crashes do not pile them up in the data directory.
///
/// Only a real directory (a symlink is never followed) named exactly
/// `.control-<pid>.tmp`, owned by `owner`, whose pid is not our own and
/// does not run, goes. Everything else next to the socket stays.
#[cfg(unix)]
fn sweep_stale_private_dirs(path: &std::path::Path, owner: u32, runs: impl Fn(u32) -> bool) {
    let Some(data_dir) = path.parent() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(data_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix(".control-"))
            .and_then(|rest| rest.strip_suffix(".tmp"))
            .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == std::process::id() || runs(pid) {
            continue;
        }
        // `symlink_metadata` does not follow a link, so a symlink named
        // like a leftover is neither inspected nor removed.
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.file_type().is_dir() || meta.uid() != owner {
            continue;
        }
        match std::fs::remove_dir_all(entry.path()) {
            Ok(()) => log::info!("control: removed leftover {}", entry.path().display()),
            Err(e) => log::warn!(
                "control: cannot remove leftover {}: {e}",
                entry.path().display()
            ),
        }
    }
}

/// Whether a process with `pid` exists. `kill` with signal 0 only checks:
/// `ESRCH` means no such process, while `EPERM` means one of another user.
#[cfg(unix)]
fn process_runs(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        // No process has a pid beyond `pid_t`.
        return false;
    };
    // SAFETY: signal 0 delivers nothing; it only reports whether `pid` exists.
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// Connect needs write permission on the socket file on Linux and
/// macOS, so mode 0600 leaves the socket to its owner. On macOS an
/// inherited ACL entry survives the chmod; `check_peer` refuses the
/// other users such an entry lets connect.
#[cfg(unix)]
fn restrict_to_owner(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

// =========================================================
// Lifecycle reactor
//
// Watches the `controlChannel.enabled` setting and starts or
// stops the Unix socket server accordingly. Runs as an async
// task for the lifetime of the app.
// =========================================================

/// Starts a server, or logs why it could not bind.
fn start_server(
    registry: &Arc<HandlerRegistry>,
    host: &Arc<dyn ControlHost>,
) -> Option<ControlServer> {
    let mut server = ControlServer::new(Arc::clone(registry));
    match server.start(host) {
        Ok(()) => Some(server),
        Err(e) => {
            log::error!(
                "control: failed to open {}: {e}",
                host.socket_path().display()
            );
            None
        }
    }
}

/// What the reactor and the handle share, behind one lock.
struct ReactorState {
    server: Option<ControlServer>,
    /// Set by `ControlHandle::stop`. The reactor starts no server once it
    /// is set, since a quit that comes before the reactor's first start, or
    /// between two of them, finds no server to stop.
    stopped: bool,
}

impl ReactorState {
    /// Starts a server unless the handle was stopped or one runs already.
    fn start_unless_stopped(
        &mut self,
        registry: &Arc<HandlerRegistry>,
        host: &Arc<dyn ControlHost>,
    ) {
        if self.stopped || self.server.is_some() {
            return;
        }
        self.server = start_server(registry, host);
    }
}

/// What stops the control server from outside the reactor, at quit.
#[derive(Clone)]
pub struct ControlHandle {
    state: Arc<std::sync::Mutex<ReactorState>>,
}

impl ControlHandle {
    fn new() -> Self {
        Self {
            state: Arc::new(std::sync::Mutex::new(ReactorState {
                server: None,
                stopped: false,
            })),
        }
    }

    /// Stops the server and removes its socket file, unless another
    /// process has bound the path since: a predecessor that quits after
    /// an update restarted the app must leave its successor's socket.
    /// The reactor starts no server after this.
    pub fn stop(&self) {
        let mut state = lock_ignoring_poison(&self.state);
        state.stopped = true;
        if let Some(mut server) = state.server.take() {
            server.stop();
        }
    }
}

pub fn start_control_server_reactor(
    host: Arc<dyn ControlHost>,
    notifier: &Arc<SettingsNotifier>,
    store: &Arc<dyn SettingsStore>,
) -> ControlHandle {
    let initial_enabled: bool = store
        .get("controlChannel.enabled")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or(false);

    let enabled_watch: SettingsWatch<bool> =
        notifier.watch_with_initial("controlChannel.enabled", Value::from(initial_enabled));

    let handle = ControlHandle::new();
    crate::runtime::spawn(run_reactor(
        handle.clone(),
        host,
        enabled_watch,
        initial_enabled,
    ));
    handle
}

/// The reactor task: it keeps the server in `handle` running exactly
/// while the setting is on, until the notifier is dropped.
async fn run_reactor(
    handle: ControlHandle,
    host: Arc<dyn ControlHost>,
    mut enabled_watch: SettingsWatch<bool>,
    initial_enabled: bool,
) {
    let state = &handle.state;

    // Build the handler registry once and share it across
    // server restarts.
    let mut registry = HandlerRegistry::new();
    handlers::register_all(&mut registry);
    let registry = Arc::new(registry);

    // Start immediately if the setting is already enabled. The lock is
    // held from before the bind until the server is stored, so a
    // `ControlHandle::stop` that comes while the socket file appears
    // waits and then stops this server instead of finding none.
    if initial_enabled {
        state
            .lock()
            .expect("not poisoned")
            .start_unless_stopped(&registry, &host);
    }

    // React to setting changes for the lifetime of the app.
    loop {
        let Some(new_enabled) = enabled_watch.changed().await else {
            break; // Notifier dropped, the app is shutting down.
        };

        let mut state = state.lock().expect("not poisoned");
        if new_enabled {
            state.start_unless_stopped(&registry, &host);
        } else if let Some(mut s) = state.server.take() {
            s.stop();
        }
    }

    // Final cleanup on exit.
    if let Some(mut s) = state.lock().expect("not poisoned").server.take() {
        s.stop();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    async fn read_all(input: &[u8]) -> Vec<std::io::Result<RequestLine>> {
        let mut reader = tokio::io::BufReader::new(input);
        let mut lines = Vec::new();
        loop {
            let next = read_request_line(&mut reader).await;
            let done = !matches!(next, Ok(RequestLine::Line(_)));
            lines.push(next);
            if done {
                return lines;
            }
        }
    }

    #[tokio::test]
    async fn reads_newline_delimited_requests_until_eof() {
        let lines = read_all(b"{\"a\":1}\n{\"b\":2}").await;
        let lines: Vec<RequestLine> = lines.into_iter().map(|l| l.expect("read")).collect();
        assert_eq!(
            lines,
            vec![
                RequestLine::Line("{\"a\":1}\n".into()),
                RequestLine::Line("{\"b\":2}".into()),
                RequestLine::Eof,
            ]
        );
    }

    #[tokio::test]
    async fn accepts_a_request_of_exactly_the_limit() {
        let mut input = vec![b'x'; MAX_REQUEST_BYTES];
        input.push(b'\n');
        let lines = read_all(&input).await;
        assert!(matches!(&lines[0], Ok(RequestLine::Line(l)) if l.len() == MAX_REQUEST_BYTES + 1));
    }

    // A client that never sends a newline, or one huge line, must not
    // grow the host's buffer without bound.
    #[tokio::test]
    async fn stops_at_an_oversized_request() {
        let input = vec![b'x'; MAX_REQUEST_BYTES + 2];
        let lines = read_all(&input).await;
        assert!(
            matches!(lines[0], Ok(RequestLine::TooLong)),
            "{:?}",
            lines[0]
        );
        assert_eq!(lines.len(), 1);
    }

    // A client that streams bytes forever without a newline: the read
    // must end after the limit instead of buffering the whole stream.
    #[tokio::test]
    async fn stops_reading_an_endless_line_at_the_limit() {
        let mut reader = tokio::io::BufReader::new(tokio::io::repeat(b'x'));
        let line = read_request_line(&mut reader).await.expect("read");
        assert_eq!(line, RequestLine::TooLong);
    }

    #[tokio::test]
    async fn stops_at_an_oversized_line_followed_by_more() {
        let mut input = vec![b'x'; MAX_REQUEST_BYTES + 1];
        input.extend_from_slice(b"\n{}\n");
        let lines = read_all(&input).await;
        assert!(
            matches!(lines[0], Ok(RequestLine::TooLong)),
            "{:?}",
            lines[0]
        );
    }

    #[tokio::test]
    async fn rejects_invalid_utf8() {
        let lines = read_all(b"\xff\xfe\n").await;
        assert!(lines[0].is_err());
    }
}

#[cfg(all(test, unix))]
mod socket_tests {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    use std::path::Path;

    use super::*;

    // The tests run under whatever umask the test runner has and never
    // change it: the umask is process-wide and tests run in parallel.

    /// The names in `dir`, sorted.
    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("test dir is readable")
            .map(|entry| {
                entry
                    .expect("test dir entry is readable")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// The permission bits of `path`, in octal.
    fn mode(path: &Path) -> String {
        let mode = std::fs::metadata(path)
            .expect("path exists")
            .permissions()
            .mode();
        format!("{:o}", mode & 0o777)
    }

    #[tokio::test]
    async fn opens_a_0600_socket_at_the_path_and_leaves_no_private_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");

        let (listener, _) = bind_restricted(&path, restrict_to_owner).expect("socket opens");

        assert_eq!(mode(&path), "600");
        let file_type = std::fs::metadata(&path).expect("socket exists").file_type();
        assert!(file_type.is_socket());
        assert_eq!(entries(dir.path()), vec!["control.sock"]);
        let _client = tokio::net::UnixStream::connect(&path)
            .await
            .expect("the owner connects");
        listener.accept().await.expect("the server accepts");
    }

    #[tokio::test]
    async fn restricts_the_socket_in_a_private_dir_before_it_appears_at_the_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        let mut private_dir_mode = None;

        let (_listener, _) = bind_restricted(&path, |private| {
            assert!(
                !path.exists(),
                "the socket is at the path before its mode is set"
            );
            assert_ne!(private, path.as_path());
            private_dir_mode = Some(mode(private.parent().expect("socket has a parent")));
            restrict_to_owner(private)
        })
        .expect("socket opens");

        assert_eq!(private_dir_mode.as_deref(), Some("700"));
    }

    #[tokio::test]
    async fn a_failed_restriction_removes_the_socket_and_its_private_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");

        let error = bind_restricted(&path, |_| Err(std::io::Error::other("refused")))
            .expect_err("restriction fails");

        assert_eq!(error.to_string(), "refused");
        assert_eq!(entries(dir.path()), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_failed_bind_removes_the_private_dir() {
        // A data dir whose `control.sock` fits a socket address (104 bytes
        // on macOS, 108 on Linux, with the terminating NUL) while the
        // private path below it does not, so the bind fails after the
        // private dir exists.
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path().as_os_str().len();
        let padding = 100usize
            .checked_sub(base + "/".len() + "/control.sock".len())
            .expect("temp dir path leaves room for padding");
        let data_dir = dir.path().join("d".repeat(padding));
        std::fs::create_dir_all(&data_dir).expect("padded data dir");
        let path = data_dir.join("control.sock");
        let private = private_dir(&path).join("control.sock");
        assert!(path.as_os_str().len() < 104, "{}", path.display());
        assert!(private.as_os_str().len() > 108, "{}", private.display());

        let error = bind_restricted(&path, restrict_to_owner).expect_err("bind fails");

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(entries(&data_dir), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_failed_link_removes_the_socket_and_its_private_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        std::fs::create_dir(&path).expect("directory in the socket's place");
        std::fs::write(path.join("keep"), "kept").expect("file in that directory");

        bind_restricted(&path, restrict_to_owner).expect_err("link onto a directory fails");

        assert_eq!(entries(dir.path()), vec!["control.sock"]);
        assert_eq!(
            std::fs::read_to_string(path.join("keep")).expect("file is still there"),
            "kept"
        );
    }

    #[tokio::test]
    async fn a_leftover_private_dir_does_not_block_the_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        let leftover = private_dir(&path);
        std::fs::create_dir(&leftover).expect("leftover private dir");
        std::fs::write(leftover.join("control.sock"), "").expect("leftover file");

        let (_listener, _) = bind_restricted(&path, restrict_to_owner).expect("socket opens");

        assert_eq!(entries(dir.path()), vec!["control.sock"]);
    }

    /// A pid no process has: above every kernel's pid limit, yet a valid `pid_t`.
    const NO_SUCH_PID: u32 = i32::MAX as u32;

    fn leftover(dir: &Path, pid: u32) -> PathBuf {
        let leftover = dir.join(format!(".control-{pid}.tmp"));
        std::fs::create_dir(&leftover).expect("leftover dir");
        std::fs::write(leftover.join("control.sock"), "").expect("leftover file");
        leftover
    }

    #[test]
    fn the_sweep_removes_leftovers_of_pids_that_do_not_run() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        leftover(dir.path(), NO_SUCH_PID);

        sweep_stale_private_dirs(&path, own_uid(), process_runs);

        assert_eq!(entries(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn the_sweep_keeps_leftovers_of_running_pids_and_our_own() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        // SAFETY: getppid has no preconditions.
        let parent = u32::try_from(unsafe { libc::getppid() }).expect("positive pid");
        leftover(dir.path(), parent);
        leftover(dir.path(), std::process::id());

        // Our own pid never counts as stale, whatever `runs` says.
        sweep_stale_private_dirs(&path, own_uid(), |pid| pid == parent);

        assert_eq!(entries(dir.path()).len(), 2);
        assert!(process_runs(parent));
        assert!(process_runs(std::process::id()));
        assert!(!process_runs(NO_SUCH_PID));
    }

    #[test]
    fn the_sweep_keeps_leftovers_of_another_owner() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        leftover(dir.path(), NO_SUCH_PID);

        sweep_stale_private_dirs(&path, own_uid().wrapping_add(1), process_runs);

        assert_eq!(
            entries(dir.path()),
            vec![format!(".control-{NO_SUCH_PID}.tmp")]
        );
    }

    #[test]
    fn the_sweep_touches_only_directories_named_like_a_leftover() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        let outside = tempfile::tempdir().expect("outside dir");
        std::fs::write(outside.path().join("precious"), "kept").expect("file");
        let names = [
            ".control-abc.tmp",
            ".control-.tmp",
            ".control--5.tmp",
            ".control-99999999999.tmp",
            ".control-123.tmpx",
            "control-123.tmp",
            "other",
        ];
        for name in names {
            std::fs::create_dir(dir.path().join(name)).expect("bystander dir");
        }
        std::fs::write(
            dir.path().join(format!(".control-{NO_SUCH_PID}.tmp")),
            "file",
        )
        .expect("a file named like a leftover");
        let link = dir.path().join(format!(".control-{}.tmp", NO_SUCH_PID - 1));
        std::os::unix::fs::symlink(outside.path(), &link).expect("symlink");
        std::fs::write(&path, "socket stand-in").expect("socket path");

        sweep_stale_private_dirs(&path, own_uid(), |_| false);

        assert_eq!(entries(dir.path()).len(), names.len() + 3);
        assert!(
            std::fs::symlink_metadata(&link)
                .expect("link stays")
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(outside.path().join("precious")).expect("target intact"),
            "kept"
        );
    }

    #[test]
    fn the_sweep_tolerates_a_missing_data_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("missing").join("control.sock");

        sweep_stale_private_dirs(&path, own_uid(), |_| false);

        assert_eq!(entries(dir.path()), Vec::<String>::new());
    }

    #[tokio::test]
    async fn starting_the_server_sweeps_leftovers_of_dead_pids() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        leftover(dir.path(), NO_SUCH_PID);

        let (listener, _id) = bind_over(&path).expect("socket opens");

        assert_eq!(entries(dir.path()), vec!["control.sock"]);
        drop(listener);
    }

    #[tokio::test]
    async fn a_missing_data_dir_fails_without_creating_anything() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("missing").join("control.sock");

        let error = bind_restricted(&path, restrict_to_owner).expect_err("no data dir");

        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(entries(dir.path()), Vec::<String>::new());
    }
}

#[cfg(all(test, unix))]
mod takeover_tests {
    use std::os::unix::net::UnixListener as StdListener;
    use std::time::Duration;

    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::host::testing::MockControlHost;
    use super::*;

    fn server(
        socket: &std::path::Path,
        recheck: Duration,
    ) -> (ControlServer, Arc<dyn ControlHost>) {
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.to_path_buf());
        let mut registry = HandlerRegistry::new();
        handlers::register_all(&mut registry);
        (
            ControlServer::with_recheck(Arc::new(registry), recheck),
            host,
        )
    }

    async fn status(path: &std::path::Path) -> Value {
        let stream = tokio::net::UnixStream::connect(path)
            .await
            .expect("server is listening");
        let (reader, mut writer) = stream.into_split();
        writer
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"status\"}\n")
            .await
            .expect("request is sent");
        let mut line = String::new();
        BufReader::new(reader)
            .read_line(&mut line)
            .await
            .expect("response is read");
        serde_json::from_str(&line).expect("response is JSON")
    }

    async fn wait_until(mut done: impl FnMut() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the condition did not become true");
    }

    // The single-instance guard has decided this process is the primary,
    // so a socket with a live listener belongs to a predecessor on its way
    // out (an update restarts the app while the old one quits).
    #[tokio::test]
    async fn a_socket_a_live_predecessor_still_holds_is_taken_over() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let _predecessor = StdListener::bind(&socket).expect("predecessor binds");
        let (mut server, host) = server(&socket, Duration::from_secs(3600));

        server.start(&host).expect("takes over");

        assert_eq!(status(&socket).await["result"]["ready"], true);
        server.stop();
    }

    // A connect to a socket whose accept queue is full blocks on Linux, and
    // the takeover runs under the lock that quit waits for, so the takeover
    // makes no connection at all. A connection would sit in the
    // predecessor's accept queue.
    #[tokio::test]
    async fn the_takeover_makes_no_connection_to_the_predecessor() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let predecessor = StdListener::bind(&socket).expect("predecessor binds");
        predecessor
            .set_nonblocking(true)
            .expect("the accept does not wait");

        let _ours = bind_over(&socket).expect("takes over");

        let accepted = predecessor.accept();
        assert!(
            matches!(&accepted, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "the predecessor got a connection: {accepted:?}"
        );
    }

    #[tokio::test]
    async fn the_predecessors_cleanup_leaves_the_new_socket_alone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let predecessor = StdListener::bind(&socket).expect("predecessor binds");
        let theirs = SocketId::of(&socket).expect("socket exists");
        drop(predecessor);
        std::fs::remove_file(&socket).expect("taken over");
        let _ours = StdListener::bind(&socket).expect("we bind");

        let removed = remove_socket_if(&socket, theirs);

        assert!(!removed);
        assert!(socket.exists());
    }

    #[tokio::test]
    async fn stop_removes_the_socket_it_bound() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server(&socket, Duration::from_secs(3600));
        server.start(&host).expect("starts");

        server.stop();

        assert!(!socket.exists());
    }

    #[tokio::test]
    async fn stop_keeps_a_socket_another_process_bound_in_the_meantime() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server(&socket, Duration::from_secs(3600));
        server.start(&host).expect("starts");
        std::fs::remove_file(&socket).expect("a successor removes ours");
        let _successor = StdListener::bind(&socket).expect("and binds its own");

        server.stop();

        assert!(socket.exists());
    }

    /// A server over a mock host that a test can tell what to do when the
    /// server prepares the socket directory.
    fn server_with_mock(
        socket: &std::path::Path,
        recheck: Duration,
    ) -> (ControlServer, Arc<MockControlHost>) {
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.to_path_buf());
        let mut registry = HandlerRegistry::new();
        handlers::register_all(&mut registry);
        (
            ControlServer::with_recheck(Arc::new(registry), recheck),
            host,
        )
    }

    fn prepare_calls(host: &MockControlHost) -> usize {
        host.prepare_calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[tokio::test]
    async fn starting_prepares_the_socket_directory_before_binding() {
        let dir = tempfile::tempdir().expect("temp dir");
        let missing = dir.path().join("short");
        let socket = missing.join("control.sock");
        let (mut server, host) = server_with_mock(&socket, Duration::from_secs(3600));
        *host.prepare_creates.lock().expect("not poisoned") = Some(missing);

        server
            .start(&(host.clone() as Arc<dyn ControlHost>))
            .expect("starts");

        assert_eq!(prepare_calls(&host), 1);
        assert_eq!(status(&socket).await["result"]["ready"], true);
        server.stop();
    }

    #[tokio::test]
    async fn a_directory_that_cannot_be_prepared_keeps_the_server_from_starting() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server_with_mock(&socket, Duration::from_secs(3600));
        host.prepare_failures
            .store(1, std::sync::atomic::Ordering::SeqCst);

        let error = server
            .start(&(host.clone() as Arc<dyn ControlHost>))
            .expect_err("start fails");

        assert!(error.to_string().contains("refused"), "{error}");
        assert!(!socket.exists());
    }

    #[tokio::test]
    async fn a_missing_socket_prepares_the_directory_before_it_is_bound_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let short = dir.path().join("short");
        let socket = short.join("control.sock");
        let (mut server, host) = server_with_mock(&socket, Duration::from_millis(20));
        *host.prepare_creates.lock().expect("not poisoned") = Some(short.clone());
        server
            .start(&(host.clone() as Arc<dyn ControlHost>))
            .expect("starts");
        let before = prepare_calls(&host);

        std::fs::remove_dir_all(&short).expect("the directory goes with the file");
        wait_until(|| socket.exists()).await;

        assert!(prepare_calls(&host) > before);
        assert_eq!(status(&socket).await["result"]["ready"], true);
        server.stop();
    }

    #[tokio::test]
    async fn a_refused_directory_keeps_the_socket_away_until_a_later_tick_prepares_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server_with_mock(&socket, Duration::from_millis(20));
        server
            .start(&(host.clone() as Arc<dyn ControlHost>))
            .expect("starts");
        host.prepare_failures
            .store(usize::MAX, std::sync::atomic::Ordering::SeqCst);
        let after_start = prepare_calls(&host);

        std::fs::remove_file(&socket).expect("the file goes");
        // Several ticks run into the refusal; none may bind the socket.
        wait_until(|| prepare_calls(&host) >= after_start + 3).await;
        assert!(
            !socket.exists(),
            "the socket was bound in a refused directory"
        );

        host.prepare_failures
            .store(0, std::sync::atomic::Ordering::SeqCst);
        wait_until(|| socket.exists()).await;
        assert_eq!(status(&socket).await["result"]["ready"], true);
        server.stop();
    }

    /// A `stop` that comes while the server rebinds a missing socket must
    /// wait for the rebind and remove the socket it bound. At quit the
    /// process ends right after `stop` returns, so nothing may bind the
    /// path after that.
    #[tokio::test]
    async fn a_stop_waits_for_a_rebind_and_leaves_no_socket() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc::{RecvTimeoutError, channel};

        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server_with_mock(&socket, Duration::from_millis(20));
        server
            .start(&(host.clone() as Arc<dyn ControlHost>))
            .expect("starts");

        // The hook holds the first directory preparation after the start,
        // which is the rebind's.
        let (entered_tx, entered_rx) = channel::<()>();
        let (release_tx, release_rx) = channel::<()>();
        let release_rx = std::sync::Mutex::new(release_rx);
        let first = AtomicBool::new(true);
        *host.prepare_hook.lock().expect("not poisoned") = Some(Arc::new(move || {
            if !first.swap(false, Ordering::SeqCst) {
                return;
            }
            entered_tx.send(()).expect("the test waits for it");
            release_rx
                .lock()
                .expect("not poisoned")
                .recv_timeout(Duration::from_secs(10))
                .expect("the test releases the rebind");
        }));
        std::fs::remove_file(&socket).expect("the file goes");
        entered_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the server starts to rebind");

        let (stopped_tx, stopped_rx) = channel::<()>();
        let stopping = std::thread::spawn(move || {
            server.stop();
            stopped_tx.send(()).expect("the test waits for it");
        });
        // 200 ms shows that `stop` had not returned yet, not that it waits
        // for the rebind. The final `!socket.exists()` pins that: a `stop`
        // that does not wait leaves the rebound socket behind.
        assert_eq!(
            stopped_rx.recv_timeout(Duration::from_millis(200)),
            Err(RecvTimeoutError::Timeout),
            "stop returned while a rebind was running"
        );

        release_tx.send(()).expect("the rebind waits for it");
        stopped_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("stop returns once the rebind is done");
        stopping.join().expect("stop does not panic");
        assert!(!socket.exists(), "the rebind left its socket behind");
    }

    /// A rebind that panics under the `bound` lock poisons it. The quit
    /// that follows runs `stop` on the main thread, which must not panic
    /// as well.
    #[tokio::test]
    async fn a_stop_after_a_panicking_rebind_does_not_panic() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server_with_mock(&socket, Duration::from_millis(20));
        server
            .start(&(host.clone() as Arc<dyn ControlHost>))
            .expect("starts");
        let first = AtomicBool::new(true);
        *host.prepare_hook.lock().expect("not poisoned") = Some(Arc::new(move || {
            if first.swap(false, Ordering::SeqCst) {
                panic!("the host fails while the server rebinds");
            }
        }));
        std::fs::remove_file(&socket).expect("the file goes");
        // The panic unwinds out of the tick arm and releases the lock last,
        // so a poisoned lock shows that it has happened.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !server.bound.is_poisoned() {
            assert!(
                std::time::Instant::now() < deadline,
                "the rebind did not panic"
            );
            std::thread::yield_now();
        }

        server.stop();
    }

    #[tokio::test]
    async fn the_server_binds_again_when_its_socket_file_is_gone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server(&socket, Duration::from_millis(20));
        server.start(&host).expect("starts");

        std::fs::remove_file(&socket).expect("the file goes");
        wait_until(|| socket.exists()).await;

        assert_eq!(status(&socket).await["result"]["ready"], true);
        server.stop();
    }

    // Two live instances never fight over the path: a socket that is
    // there but not ours belongs to a process that took over, so only a
    // missing file is bound again.
    #[tokio::test]
    async fn a_socket_another_process_bound_instead_of_ours_is_left_alone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server(&socket, Duration::from_millis(20));
        server.start(&host).expect("starts");
        // The 20 ms watcher can bind the path again between the removal and
        // the successor's bind. That is the server doing its job, so the
        // successor removes the file and tries again.
        let mut successor = None;
        for _ in 0..20 {
            crate::best_effort::remove_file(&socket);
            if let Ok(listener) = StdListener::bind(&socket) {
                successor = Some(listener);
                break;
            }
        }
        let _successor = successor.expect("another process binds");
        let theirs = SocketId::of(&socket).expect("socket exists");

        tokio::time::sleep(Duration::from_millis(200)).await;

        assert_eq!(SocketId::of(&socket), Some(theirs));
        server.stop();
    }

    // A process that binds the path between the existence check and the
    // final step of a bind must keep its socket: two live instances never
    // fight over the path.
    #[tokio::test]
    async fn binding_never_replaces_a_socket_that_is_already_at_the_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let _foreign = StdListener::bind(&socket).expect("another process binds");
        let theirs = SocketId::of(&socket).expect("socket exists");

        let error = bind_restricted(&socket, restrict_to_owner).expect_err("the path is taken");

        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(SocketId::of(&socket), Some(theirs));
        assert!(!private_dir(&socket).exists());
    }

    #[tokio::test]
    async fn the_rebind_step_leaves_a_socket_that_appeared_in_the_meantime() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let _foreign = StdListener::bind(&socket).expect("another process binds");
        let theirs = SocketId::of(&socket).expect("socket exists");

        let error = rebind(&socket).expect_err("the path is taken");

        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(SocketId::of(&socket), Some(theirs));
    }

    /// Binds `socket` while another process takes the path over right
    /// after the link: it removes our file and binds its own. Returns the
    /// id the bind reports, the id of the file this bind linked, and the
    /// successor's listener, which must stay open.
    fn bind_with_a_successor_after_the_link(
        socket: &std::path::Path,
    ) -> (SocketId, SocketId, StdListener) {
        let linked = std::cell::Cell::new(None);
        let successor = std::cell::RefCell::new(None);
        let (_listener, reported) =
            bind_restricted_with(socket, restrict_to_owner, |private, path| {
                std::fs::hard_link(private, path)?;
                linked.set(SocketId::of(private));
                std::fs::remove_file(path)?;
                *successor.borrow_mut() = Some(StdListener::bind(path)?);
                Ok(())
            })
            .expect("the bind succeeds");
        (
            reported,
            linked.get().expect("the link step ran"),
            successor.into_inner().expect("the successor bound"),
        )
    }

    // The id of a bound socket is what `stop` removes by. Read from the
    // path after the link, it would name a successor's file.
    #[tokio::test]
    async fn a_successor_between_the_link_and_the_read_does_not_become_our_socket() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");

        let (reported, ours, _successor) = bind_with_a_successor_after_the_link(&socket);

        assert_eq!(reported, ours, "the bind reported another file's id");
    }

    #[tokio::test]
    async fn removing_by_the_reported_id_leaves_a_successors_socket() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (reported, _ours, _successor) = bind_with_a_successor_after_the_link(&socket);

        let removed = remove_socket_if(&socket, reported);

        assert!(!removed);
        assert!(socket.exists(), "the successor's socket was removed");
    }

    /// Binds `socket` over a previous owner whose own rebind tick links a
    /// socket of its own at the path in each of the first `races` link
    /// steps, so the successor's link finds the path taken. Returns the
    /// result and how often the link step ran.
    fn take_over_with_racing_rebinds(
        socket: &std::path::Path,
        races: usize,
    ) -> (std::io::Result<(tokio::net::UnixListener, SocketId)>, usize) {
        let calls = std::cell::Cell::new(0);
        let racers = std::cell::RefCell::new(Vec::new());
        let result = bind_over_with(socket, |private, path| {
            calls.set(calls.get() + 1);
            if calls.get() <= races {
                racers.borrow_mut().push(StdListener::bind(path)?);
            }
            std::fs::hard_link(private, path)
        });
        (result, calls.get())
    }

    // The previous owner's rebind tick can link its socket between the
    // takeover's removal of the path and its own link. The takeover is
    // the newer instance and must not give up because of that.
    #[tokio::test]
    async fn a_takeover_tries_again_when_a_rebind_linked_the_path_first() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");

        let (result, link_steps) = take_over_with_racing_rebinds(&socket, 1);

        let (_listener, id) = result.expect("the second try binds");
        assert_eq!(link_steps, 2);
        assert_eq!(SocketId::of(&socket), Some(id));
    }

    #[tokio::test]
    async fn a_takeover_gives_up_after_one_more_try() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");

        let (result, link_steps) = take_over_with_racing_rebinds(&socket, 2);

        let error = result.expect_err("the path stays taken");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(link_steps, 2);
    }

    // `stop` removes a socket by the identity read before the link, so the
    // linked file must carry the same device and inode as the private one.
    #[tokio::test]
    async fn the_linked_socket_has_the_identity_the_bind_reports() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");

        let (_listener, reported) =
            bind_restricted(&socket, restrict_to_owner).expect("the bind succeeds");

        assert_eq!(SocketId::of(&socket), Some(reported));
    }

    #[tokio::test]
    async fn the_startup_takeover_still_replaces_a_stale_socket() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let stale = StdListener::bind(&socket).expect("predecessor binds");
        let theirs = SocketId::of(&socket).expect("socket exists");
        drop(stale);

        let (_listener, id) = bind_over(&socket).expect("takes over");

        assert_ne!(id, theirs);
        assert_eq!(SocketId::of(&socket), Some(id));
    }

    #[tokio::test]
    async fn a_bind_failure_is_returned_not_swallowed() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("missing").join("control.sock");
        let (mut server, host) = server(&socket, Duration::from_secs(3600));

        let error = server.start(&host).expect_err("no directory to bind in");

        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }
}

#[cfg(all(test, unix))]
mod dispatch_tests {
    use serde_json::json;

    use super::host::testing::MockControlHost;
    use super::*;

    fn registry() -> HandlerRegistry {
        let mut registry = HandlerRegistry::new();
        handlers::register_all(&mut registry);
        registry
    }

    fn dispatch(line: &str, host: &MockControlHost) -> Value {
        process_request(line, &registry(), host)
    }

    #[test]
    fn every_method_of_the_api_is_registered() {
        let registry = registry();

        for method in [
            "show",
            "hide",
            "toggle",
            "dismiss",
            "query",
            "status",
            "windows",
            "info",
            "snapshot",
            "window.open",
            "window.close",
            "window.snapshot",
            "window.screenshot",
        ] {
            assert!(registry.get(method).is_some(), "{method}");
        }
    }

    #[test]
    fn a_known_method_answers_with_its_result_and_the_request_id() {
        let host = MockControlHost::default();

        let response = dispatch(r#"{"jsonrpc":"2.0","id":7,"method":"toggle"}"#, &host);

        assert_eq!(
            response,
            json!({"jsonrpc": "2.0", "id": 7, "result": {"ok": true}})
        );
        assert_eq!(host.calls(), vec!["toggle"]);
    }

    #[test]
    fn params_reach_the_handler() {
        let host = MockControlHost::default();

        dispatch(
            r#"{"jsonrpc":"2.0","id":1,"method":"query","params":{"text":"Safari"}}"#,
            &host,
        );

        assert_eq!(host.calls(), vec!["set_query Safari"]);
    }

    #[test]
    fn a_handler_error_becomes_an_error_object_with_its_code() {
        let host = MockControlHost::default();
        *host.fail_with.lock().expect("not poisoned") = Some(|| handler::ControlError::Internal {
            message: "boom".to_string(),
        });

        let response = dispatch(r#"{"jsonrpc":"2.0","id":2,"method":"show"}"#, &host);

        assert_eq!(
            response,
            json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -3, "message": "boom"}})
        );
    }

    #[test]
    fn text_that_is_not_json_is_a_parse_error_with_a_null_id() {
        let response = dispatch("not json", &MockControlHost::default());

        assert_eq!(
            response,
            json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})
        );
    }

    #[test]
    fn a_request_without_a_method_is_invalid_and_keeps_its_id() {
        let response = dispatch(r#"{"jsonrpc":"2.0","id":3}"#, &MockControlHost::default());

        assert_eq!(response["id"], 3);
        assert_eq!(response["error"]["code"], -32600);
    }

    #[test]
    fn a_method_only_the_host_knows_is_answered_by_the_host() {
        let host = MockControlHost::default();
        *host.extra.lock().expect("not poisoned") =
            Some(("update.status".to_string(), json!({"phase": "idle"})));

        let response = dispatch(
            r#"{"jsonrpc":"2.0","id":5,"method":"update.status","params":{"a":1}}"#,
            &host,
        );

        assert_eq!(
            response,
            json!({"jsonrpc": "2.0", "id": 5, "result": {"phase": "idle"}})
        );
        assert_eq!(host.calls(), vec![r#"command update.status {"a":1}"#]);
    }

    #[test]
    fn a_built_in_method_wins_over_a_host_method_of_the_same_name() {
        let host = MockControlHost::default();
        *host.extra.lock().expect("not poisoned") = Some(("toggle".to_string(), json!("host")));

        dispatch(r#"{"jsonrpc":"2.0","id":6,"method":"toggle"}"#, &host);

        assert_eq!(host.calls(), vec!["toggle"]);
    }

    #[test]
    fn an_unknown_method_is_not_found() {
        let host = MockControlHost::default();

        let response = dispatch(r#"{"jsonrpc":"2.0","id":4,"method":"explode"}"#, &host);

        assert_eq!(response["error"]["code"], -32601);
        assert_eq!(response["error"]["message"], "Method not found: explode");
        assert!(host.calls().is_empty());
    }
}

#[cfg(all(test, unix))]
mod server_tests {
    use std::time::Duration;

    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::host::testing::MockControlHost;
    use super::*;
    use crate::settings::FileSettingsStore;

    /// Send one request line over the socket and read the response line.
    async fn call(path: &std::path::Path, request: &str) -> Value {
        let stream = tokio::net::UnixStream::connect(path)
            .await
            .expect("server is listening");
        let (reader, mut writer) = stream.into_split();
        writer
            .write_all(format!("{request}\n").as_bytes())
            .await
            .expect("request is sent");
        let mut line = String::new();
        BufReader::new(reader)
            .read_line(&mut line)
            .await
            .expect("response is read");
        serde_json::from_str(&line).expect("response is JSON")
    }

    async fn wait_for(path: &std::path::Path, present: bool) {
        for _ in 0..200 {
            if path.exists() == present {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{} did not become present={present}", path.display());
    }

    #[tokio::test]
    async fn a_started_server_answers_json_rpc_over_its_socket_and_stop_removes_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.clone());
        let as_host: Arc<dyn ControlHost> = host.clone();
        let mut registry = HandlerRegistry::new();
        handlers::register_all(&mut registry);

        let mut server = ControlServer::new(Arc::new(registry));
        server.start(&as_host).expect("server starts");
        let response = call(&socket, r#"{"jsonrpc":"2.0","id":1,"method":"status"}"#).await;
        server.stop();

        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["ready"], true);
        assert_eq!(host.calls(), vec!["status"]);
        assert!(!socket.exists());
    }

    #[tokio::test]
    async fn the_reactor_opens_the_socket_when_the_setting_turns_on_and_closes_it_when_off() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.clone());
        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        let notifier = Arc::new(SettingsNotifier::new());

        start_control_server_reactor(host, &notifier, &store);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!socket.exists(), "the channel is off by default");

        notifier.notify("controlChannel.enabled", json!(true));
        wait_for(&socket, true).await;
        let response = call(&socket, r#"{"jsonrpc":"2.0","id":9,"method":"windows"}"#).await;
        assert_eq!(response["result"], json!({"windows": []}));

        notifier.notify("controlChannel.enabled", json!(false));
        wait_for(&socket, false).await;
    }

    #[tokio::test]
    async fn the_handle_stops_the_server_and_removes_its_socket() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.clone());
        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        store.set("controlChannel.enabled", json!(true));
        let notifier = Arc::new(SettingsNotifier::new());
        let handle = start_control_server_reactor(host, &notifier, &store);
        wait_for(&socket, true).await;

        handle.stop();

        assert!(!socket.exists());
    }

    /// The socket file appears while the reactor still starts the server,
    /// before the handle can reach it. A `stop` in that window must wait
    /// for the start and then stop the server, or the server outlives the
    /// quit with its socket in place.
    #[tokio::test]
    async fn the_handle_waits_for_a_starting_server_and_then_stops_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.clone());

        let (entered_tx, entered_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = std::sync::Mutex::new(release_rx);
        *host.socket_path_hook.lock().expect("not poisoned") = Some(Arc::new(move || {
            entered_tx.send(()).expect("the test waits for it");
            release_rx
                .lock()
                .expect("not poisoned")
                .recv()
                .expect("the test releases it");
        }));

        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        store.set("controlChannel.enabled", json!(true));
        let notifier = Arc::new(SettingsNotifier::new());
        let handle = start_control_server_reactor(host, &notifier, &store);
        entered_rx.recv().expect("the reactor starts the server");

        let (stopped_tx, stopped_rx) = std::sync::mpsc::channel::<()>();
        let stopping = handle.clone();
        std::thread::spawn(move || {
            stopping.stop();
            stopped_tx.send(()).expect("the test waits for it");
        });
        assert_eq!(
            stopped_rx.recv_timeout(Duration::from_millis(200)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout),
            "stop returned while the server was still starting"
        );

        release_tx.send(()).expect("the reactor waits for it");
        stopped_rx
            .recv()
            .expect("stop returns once the start is done");
        assert!(!socket.exists(), "the server it waited for was stopped");
    }

    /// Runs `run_reactor` over a watch that starts at `enabled`, and returns
    /// once the reactor has ended. It ends when the notifier is dropped
    /// after it has delivered `changes`, so everything the reactor does
    /// about the setting has happened by then.
    async fn run_reactor_to_its_end(
        handle: &ControlHandle,
        host: &Arc<MockControlHost>,
        enabled: bool,
        changes: &[bool],
    ) {
        let notifier = SettingsNotifier::new();
        let watch = notifier.watch_with_initial("controlChannel.enabled", json!(enabled));
        for change in changes {
            notifier.notify("controlChannel.enabled", json!(change));
        }
        let task = crate::runtime::spawn(run_reactor(
            handle.clone(),
            host.clone() as Arc<dyn ControlHost>,
            watch,
            enabled,
        ));
        drop(notifier);
        tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .expect("the reactor ends once the notifier is gone")
            .expect("the reactor does not panic");
    }

    fn mock_host_at(socket: &std::path::Path) -> Arc<MockControlHost> {
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.to_path_buf());
        host
    }

    fn start_attempts(host: &MockControlHost) -> usize {
        host.prepare_calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// `stop` can run before the reactor task takes the lock for the first
    /// time, as when the app quits right after it started. The reactor
    /// must not start a server afterwards. The socket file alone cannot
    /// tell: the reactor stops a server it started when it ends.
    #[tokio::test]
    async fn a_handle_stopped_before_the_reactor_runs_starts_no_server() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = mock_host_at(&socket);
        let handle = ControlHandle::new();
        handle.stop();

        run_reactor_to_its_end(&handle, &host, true, &[]).await;

        assert_eq!(
            start_attempts(&host),
            0,
            "the reactor started a server after stop"
        );
        assert!(!socket.exists());
    }

    #[tokio::test]
    async fn a_setting_turned_on_after_stop_starts_no_server() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = mock_host_at(&socket);
        let handle = ControlHandle::new();
        handle.stop();

        run_reactor_to_its_end(&handle, &host, false, &[true]).await;

        assert_eq!(
            start_attempts(&host),
            0,
            "the reactor started a server after stop"
        );
        assert!(!socket.exists());
    }

    // A quit can find the reactor ended already, and a second quit path can
    // follow the first. Neither may start a server again or fail.
    #[tokio::test]
    async fn stopping_a_handle_whose_reactor_ended_does_nothing_twice_over() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = mock_host_at(&socket);
        let handle = ControlHandle::new();
        run_reactor_to_its_end(&handle, &host, true, &[]).await;
        assert_eq!(start_attempts(&host), 1, "the reactor started one server");

        handle.stop();
        handle.stop();

        assert_eq!(start_attempts(&host), 1);
        assert!(!socket.exists());
    }

    /// A start that panics under the state lock poisons it. `stop` runs on
    /// the main thread at quit and must not panic as well.
    #[tokio::test]
    async fn a_stop_after_a_panicking_start_does_not_panic() {
        let dir = tempfile::tempdir().expect("temp dir");
        let host = mock_host_at(&dir.path().join("control.sock"));
        *host.socket_path_hook.lock().expect("not poisoned") = Some(Arc::new(|| {
            panic!("the host fails while the server starts")
        }));
        let notifier = SettingsNotifier::new();
        let watch = notifier.watch_with_initial("controlChannel.enabled", json!(true));
        let handle = ControlHandle::new();
        let task = crate::runtime::spawn(run_reactor(
            handle.clone(),
            host as Arc<dyn ControlHost>,
            watch,
            true,
        ));

        let ended = tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .expect("the reactor ends after its panic");
        assert!(ended.is_err(), "the start did not panic");

        handle.stop();
    }

    #[tokio::test]
    async fn the_handle_leaves_a_socket_a_successor_bound() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.clone());
        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        store.set("controlChannel.enabled", json!(true));
        let notifier = Arc::new(SettingsNotifier::new());
        let handle = start_control_server_reactor(host, &notifier, &store);
        wait_for(&socket, true).await;
        std::fs::remove_file(&socket).expect("the successor replaces it");
        let _successor = std::os::unix::net::UnixListener::bind(&socket).expect("successor binds");

        handle.stop();

        assert!(socket.exists());
    }

    #[tokio::test]
    async fn the_reactor_starts_at_once_when_the_stored_setting_is_on() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.clone());
        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        store.set("controlChannel.enabled", json!(true));
        let notifier = Arc::new(SettingsNotifier::new());

        start_control_server_reactor(host, &notifier, &store);

        wait_for(&socket, true).await;
    }
}

#[cfg(all(test, unix))]
mod peer_tests {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::host::testing::MockControlHost;
    use super::*;

    // ---------- the decision ----------

    #[test]
    fn a_peer_of_the_servers_own_user_is_admitted() {
        assert_eq!(check_peer(Ok(501), 501), Ok(()));
    }

    #[test]
    fn a_peer_of_another_user_is_refused_and_both_uids_are_named() {
        let reason = check_peer(Ok(502), 501).expect_err("another user is refused");

        assert!(reason.contains("502"), "{reason}");
        assert!(reason.contains("501"), "{reason}");
    }

    #[test]
    fn a_peer_of_root_is_refused_by_a_server_of_a_user() {
        assert!(check_peer(Ok(0), 501).is_err());
    }

    #[test]
    fn a_peer_whose_credentials_cannot_be_read_is_refused() {
        let reason = check_peer(Err(std::io::Error::other("no credentials")), 501)
            .expect_err("unknown peer is refused");

        assert!(reason.contains("no credentials"), "{reason}");
    }

    // ---------- the server ----------

    /// A server on `socket` that serves peers with effective uid `owner`.
    fn server(socket: &std::path::Path, owner: u32) -> (ControlServer, Arc<MockControlHost>) {
        let host = Arc::new(MockControlHost::default());
        *host.socket.lock().expect("not poisoned") = Some(socket.to_path_buf());
        let mut registry = HandlerRegistry::new();
        handlers::register_all(&mut registry);
        let mut server = ControlServer::new(Arc::new(registry));
        server.owner = owner;
        (server, host)
    }

    /// Sends a `status` request and returns whatever line comes back,
    /// empty when the server closes the connection without answering.
    async fn status_reply(path: &std::path::Path) -> String {
        let stream = tokio::net::UnixStream::connect(path)
            .await
            .expect("server is listening");
        let (reader, mut writer) = stream.into_split();
        // A server that already closed the connection makes the write
        // fail; the reply below tells the outcome either way.
        crate::best_effort::discard(
            writer
                .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"status\"}\n")
                .await,
            "a client that went away needs no reply",
        );
        let mut line = String::new();
        crate::best_effort::discard(
            BufReader::new(reader).read_line(&mut line).await,
            "a client that went away needs no reply",
        );
        line
    }

    #[tokio::test]
    async fn a_connection_from_the_servers_own_user_is_served() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server(&socket, own_uid());
        let as_host: Arc<dyn ControlHost> = host.clone();
        server.start(&as_host).expect("server starts");

        let reply = status_reply(&socket).await;
        server.stop();

        let response: Value = serde_json::from_str(&reply).expect("response is JSON");
        assert_eq!(response["result"]["ready"], true);
        assert_eq!(host.calls(), vec!["status"]);
    }

    // The test process cannot connect as another user, so the server is
    // told to serve a uid that is not the test's.
    #[tokio::test]
    async fn a_connection_from_another_user_is_closed_without_reading_a_request() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("control.sock");
        let (mut server, host) = server(&socket, own_uid().wrapping_add(1));
        let as_host: Arc<dyn ControlHost> = host.clone();
        server.start(&as_host).expect("server starts");

        let reply = status_reply(&socket).await;
        server.stop();

        assert_eq!(reply, "");
        assert!(host.calls().is_empty(), "{:?}", host.calls());
    }
}
