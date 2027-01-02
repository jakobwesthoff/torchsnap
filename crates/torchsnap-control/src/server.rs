// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The server on the Unix socket: the bind, the check of a peer's user,
//! the connections and the JSON-RPC dispatch.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::watch as tokio_watch;

use crate::handler::HandlerRegistry;
use crate::host::ControlHost;

// =========================================================
// ControlServer
// =========================================================

/// Which file a socket path named when a server bound it. The path alone
/// cannot tell the server's own socket from one another process bound
/// there since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SocketId {
    device: u64,
    inode: u64,
}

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
fn bind_over(path: &std::path::Path) -> std::io::Result<(tokio::net::UnixListener, SocketId)> {
    if SocketId::of(path).is_some() {
        log::info!(
            path:% = path.display();
            "Took over the socket file found at {}",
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
            path:% = path.display(), reason:% = e;
            "Could not restrict the control socket {} to its owner: {e}",
            path.display()
        );
    }
    Ok((listener, id))
}

/// What the accept loop serves its connections with, and whom.
struct Service {
    registry: Arc<HandlerRegistry>,
    host: Arc<dyn ControlHost>,
    /// The effective uid a peer must have to be served.
    owner: u32,
}

pub(crate) struct ControlServer {
    registry: Arc<HandlerRegistry>,
    shutdown_tx: Option<tokio_watch::Sender<bool>>,
    /// The socket file this server bound, which `stop` removes.
    bound: Option<(PathBuf, SocketId)>,
    /// The effective uid a peer must have to be served.
    owner: u32,
}

impl ControlServer {
    pub(crate) fn new(registry: Arc<HandlerRegistry>) -> Self {
        Self {
            registry,
            shutdown_tx: None,
            bound: None,
            owner: own_uid(),
        }
    }

    /// Binds the host's socket and serves it until `stop`. A failure to
    /// bind leaves the server stopped.
    pub(crate) fn start(&mut self, host: &Arc<dyn ControlHost>) -> std::io::Result<()> {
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

    pub(crate) fn stop(&mut self) {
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
                            log::warn!(reason:% = reason; "Refused a control connection: {reason}");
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
                        log::warn!(reason:% = e; "Could not accept a control connection: {e}");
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
const MAX_REQUEST_BYTES: usize = 1024 * 1024;

/// One request line read from a client.
#[derive(Debug, PartialEq)]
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

fn json_rpc_error(id: Value, code: i64, message: &str) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "socket_tests.rs"]
mod socket_tests;

#[cfg(test)]
#[path = "takeover_tests.rs"]
mod takeover_tests;

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod dispatch_tests;

#[cfg(test)]
#[path = "peer_tests.rs"]
mod peer_tests;
