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
// The server is gated by the `control_channel.enabled` setting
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

use torchsnap_settings::SettingsStore;
use torchsnap_settings::notifier::{SettingsNotifier, SettingsWatch};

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
    torchsnap_base::best_effort::remove_file(path);
    sweep_stale_private_dirs(path, own_uid(), process_runs);
    match bind_restricted_with(path, restrict_to_owner, &mut link) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            log::info!(
                "control: {} was bound again during the takeover, replacing it once more",
                path.display()
            );
            torchsnap_base::best_effort::remove_file(path);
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

        torchsnap_base::runtime::spawn(serve(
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
            torchsnap_base::best_effort::discard(tx.send(true), "the receiver may be gone");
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
    TooLong {
        limit: usize,
    },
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
        return Ok(RequestLine::TooLong {
            limit: MAX_REQUEST_BYTES,
        });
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
            Ok(RequestLine::TooLong { .. }) => {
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
                torchsnap_base::best_effort::discard(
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
                let dispatched = torchsnap_base::runtime::spawn_blocking(move || {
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
    torchsnap_base::best_effort::remove_dir_all(&private_dir);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&private_dir)?;
    let result = bind_and_move(&private_dir.join("control.sock"), path, restrict, link);
    torchsnap_base::best_effort::remove_dir_all(&private_dir);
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
// Watches the `control_channel.enabled` setting and starts or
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
        .get("control_channel.enabled")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or(false);

    let enabled_watch: SettingsWatch<bool> =
        notifier.watch_with_initial("control_channel.enabled", Value::from(initial_enabled));

    let handle = ControlHandle::new();
    torchsnap_base::runtime::spawn(run_reactor(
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
mod tests;

#[cfg(all(test, unix))]
mod socket_tests;

#[cfg(all(test, unix))]
mod takeover_tests;

#[cfg(all(test, unix))]
mod dispatch_tests;

#[cfg(all(test, unix))]
mod server_tests;

#[cfg(all(test, unix))]
mod peer_tests;
