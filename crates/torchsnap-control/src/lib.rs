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
pub mod view_trace;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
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

use torchsnap_base::settings::SettingsStore;
use torchsnap_base::settings::notifier::{SettingsNotifier, SettingsWatch};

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

/// Binds `path` and leaves the socket to its owner. The single instance
/// guard has already decided that this process is the primary, so a socket
/// file that is still there is left over from a predecessor that ended
/// without removing it. It is removed before the bind.
///
/// The file's presence alone decides the log line. A connect to ask the
/// predecessor would block on Linux when its accept queue is full, and the
/// reactor calls this under the lock that quit waits for.
///
/// Between the bind and the chmod the file has the umask's mode. `check_peer`
/// refuses other users in that window, as it does for every connection.
#[cfg(unix)]
fn bind_over(path: &std::path::Path) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    if SocketId::of(path).is_some() {
        log::info!(
            "control: a socket file is at {}, taking it over",
            path.display()
        );
        torchsnap_base::best_effort::remove_file(path);
    }
    let listener = tokio::net::UnixListener::bind(path)?;
    // Read before anything else can replace the file: `stop` removes the
    // socket by this id, and an id read later could name a successor's.
    let id = SocketId::of(path)
        .ok_or_else(|| std::io::Error::other("the socket file is gone right after it was bound"))?;
    if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        log::warn!(
            "control: cannot restrict {} to its owner: {e}",
            path.display()
        );
    }
    Ok((listener, id))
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
    shutdown_tx: Option<tokio_watch::Sender<bool>>,
    /// The socket file this server bound, which `stop` removes.
    bound: Option<(PathBuf, SocketId)>,
    /// The effective uid a peer must have to be served.
    owner: u32,
}

#[cfg(unix)]
impl ControlServer {
    fn new(registry: Arc<HandlerRegistry>) -> Self {
        Self {
            registry,
            shutdown_tx: None,
            bound: None,
            owner: own_uid(),
        }
    }

    /// Binds the host's socket and serves it until `stop`. A failure to
    /// bind leaves the server stopped.
    fn start(&mut self, host: &Arc<dyn ControlHost>) -> std::io::Result<()> {
        let path = host.socket_path();
        let (listener, id) = bind_over(&path)?;

        let (shutdown_tx, shutdown_rx) = tokio_watch::channel(false);
        self.shutdown_tx = Some(shutdown_tx);
        self.bound = Some((path.clone(), id));

        torchsnap_base::runtime::spawn(serve(
            listener,
            path,
            id,
            Service {
                registry: Arc::clone(&self.registry),
                host: Arc::clone(host),
                owner: self.owner,
            },
            shutdown_rx,
        ));
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            torchsnap_base::best_effort::discard(tx.send(true), "the receiver may be gone");
        }
        if let Some((path, id)) = self.bound.take() {
            remove_socket_if(&path, id);
        }
    }
}

/// The accept loop. A connection whose peer is not `service.owner` is
/// closed before anything is read from it.
///
/// It runs until `stop` signals shutdown or the server is dropped, and then
/// removes the socket file at `path` if it is still the one `id` names.
#[cfg(unix)]
async fn serve(
    listener: tokio::net::UnixListener,
    path: PathBuf,
    id: SocketId,
    service: Service,
    mut shutdown_rx: tokio_watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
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
                        let shutdown = shutdown_rx.clone();
                        tokio::spawn(async move {
                            handle_connection(stream, registry, host, shutdown).await;
                        });
                    }
                    Err(e) => {
                        log::warn!("control: accept error: {e}");
                    }
                }
            }
        }
    }

    // `stop` has removed the file by now in the normal case; this covers a
    // server dropped without it.
    remove_socket_if(&path, id);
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
/// This check is the protection of the socket. The 0600 mode set after the
/// bind is a courtesy: the file has the umask's mode until then, and an
/// inheritable ACL entry on a parent directory survives the chmod on macOS.
/// The peer's uid is checked by the kernel, so it holds in all of those
/// cases.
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
///
/// A shutdown ends the connection between two requests: a request that
/// already runs still gets its response.
#[cfg(unix)]
async fn handle_connection(
    stream: tokio::net::UnixStream,
    registry: Arc<HandlerRegistry>,
    host: Arc<dyn ControlHost>,
    mut shutdown_rx: tokio_watch::Receiver<bool>,
) {
    let (reader, mut writer) = stream.into_split();
    let mut reader = tokio::io::BufReader::new(reader);

    loop {
        let request = tokio::select! {
            // A request that arrives together with the shutdown must not
            // run, so the shutdown is looked at first.
            biased;
            // The wait also ends, with an error, once the server is dropped.
            _ = shutdown_rx.wait_for(|stopped| *stopped) => break,
            request = read_request_line(&mut reader) => request,
        };
        match request {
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
                // launcher's search run on (ADR 32).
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
    /// process has bound the path since: that socket is not this server's
    /// to remove. The reactor starts no server after this.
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
