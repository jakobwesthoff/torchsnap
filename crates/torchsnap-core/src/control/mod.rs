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
// The server knows nothing about windows or a frontend. Every method
// is answered by a `ControlHost` (`host.rs`), which the embedding
// program implements over its launcher.
// =========================================================

pub mod handler;
mod handlers;
pub mod host;
pub mod snapshot;

use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::watch as tokio_watch;

use handler::HandlerRegistry;
pub use host::ControlHost;

use crate::settings::SettingsStore;
use crate::settings::notifier::{SettingsNotifier, SettingsWatch};

// =========================================================
// ControlServer
// =========================================================

struct ControlServer {
    registry: Arc<HandlerRegistry>,
    shutdown_tx: Option<tokio_watch::Sender<bool>>,
    socket_path: Option<PathBuf>,
}

impl ControlServer {
    fn new(registry: Arc<HandlerRegistry>) -> Self {
        Self {
            registry,
            shutdown_tx: None,
            socket_path: None,
        }
    }

    fn start(&mut self, host: &Arc<dyn ControlHost>) {
        let path = host.socket_path();

        // Remove any stale socket file from a previous run.
        let _ = std::fs::remove_file(&path);

        let listener = match bind_restricted(&path, restrict_to_owner) {
            Ok(l) => l,
            Err(e) => {
                log::warn!("control: failed to open {}: {e}", path.display());
                return;
            }
        };

        let (shutdown_tx, mut shutdown_rx) = tokio_watch::channel(false);
        self.shutdown_tx = Some(shutdown_tx);
        self.socket_path = Some(path.clone());

        let registry = Arc::clone(&self.registry);
        let host = Arc::clone(host);

        crate::runtime::spawn(async move {
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        match result {
                            Ok((stream, _addr)) => {
                                let registry = Arc::clone(&registry);
                                let host = Arc::clone(&host);
                                tokio::spawn(async move {
                                    handle_connection(stream, registry, host).await;
                                });
                            }
                            Err(e) => {
                                log::warn!("control: accept error: {e}");
                            }
                        }
                    }
                    _ = shutdown_rx.changed() => {
                        break;
                    }
                }
            }

            // Clean up socket file after the accept loop exits.
            let _ = std::fs::remove_file(&path);
        });
    }

    fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(path) = self.socket_path.take() {
            let _ = std::fs::remove_file(&path);
        }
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
    TooLong,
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
        return Ok(RequestLine::TooLong);
    }
    String::from_utf8(bytes)
        .map(RequestLine::Line)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Handle a single client connection. Reads newline-delimited
/// JSON-RPC requests, dispatches to the handler registry, and
/// writes newline-delimited JSON-RPC responses.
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
                    serde_json::to_vec(&response).expect("serializing JSON-RPC response");
                response_bytes.push(b'\n');
                let _ = writer.write_all(&response_bytes).await;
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
                    serde_json::to_vec(&response).expect("serializing JSON-RPC response");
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

    // 4. Look up handler
    let handler = match registry.get(method) {
        Some(h) => h,
        None => return json_rpc_error(id, -32601, &format!("Method not found: {method}")),
    };

    // 5. Call handler and build response
    match handler.handle(params, host) {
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

// =========================================================
// Socket permissions
// =========================================================

/// Open the control socket at `path` so that its mode, not the umask,
/// decides who can connect.
///
/// The socket is bound inside a private 0700 directory next to `path`,
/// given its final mode there by `restrict`, and only then renamed to
/// `path`. Other users cannot reach it inside the directory, and the
/// rename makes it reachable only once it has its final mode. The
/// directory is removed afterwards, also when a step fails; the rename
/// is the last step, so a failure leaves `path` as it was.
fn bind_restricted(
    path: &std::path::Path,
    restrict: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<tokio::net::UnixListener> {
    let private_dir = private_dir(path);
    // A run that crashed under the same pid may have left it behind.
    let _ = std::fs::remove_dir_all(&private_dir);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&private_dir)?;
    let result = bind_and_move(&private_dir.join("control.sock"), path, restrict);
    let _ = std::fs::remove_dir_all(&private_dir);
    result
}

fn bind_and_move(
    private: &std::path::Path,
    path: &std::path::Path,
    restrict: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<tokio::net::UnixListener> {
    let listener = tokio::net::UnixListener::bind(private)?;
    restrict(private)?;
    std::fs::rename(private, path)?;
    Ok(listener)
}

/// The private directory `bind_restricted` creates the socket in. The
/// pid keeps it apart from another running instance's.
fn private_dir(path: &std::path::Path) -> PathBuf {
    path.with_file_name(format!(".control-{}.tmp", std::process::id()))
}

/// Connect needs write permission on the socket file on Linux and
/// macOS, so mode 0600 leaves the socket to its owner. On macOS an
/// inherited ACL entry survives the chmod
/// (`01KWH4J9BPTRAYF451YZD2145V-control-socket-has-no-peer-check-and-startup-unlinks-an-existing-socket.md`).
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

pub fn start_control_server_reactor(
    host: Arc<dyn ControlHost>,
    notifier: &Arc<SettingsNotifier>,
    store: &Arc<dyn SettingsStore>,
) {
    let initial_enabled: bool = store
        .get("controlChannel.enabled")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or(false);

    let mut enabled_watch: SettingsWatch<bool> =
        notifier.watch_with_initial("controlChannel.enabled", Value::from(initial_enabled));

    crate::runtime::spawn(async move {
        // Build the handler registry once and share it across
        // server restarts.
        let mut registry = HandlerRegistry::new();
        handlers::register_all(&mut registry);
        let registry = Arc::new(registry);

        let mut server: Option<ControlServer> = None;

        // Start immediately if the setting is already enabled.
        if initial_enabled {
            let mut s = ControlServer::new(Arc::clone(&registry));
            s.start(&host);
            server = Some(s);
        }

        // React to setting changes for the lifetime of the app.
        loop {
            let Some(new_enabled) = enabled_watch.changed().await else {
                break; // Notifier dropped — app shutting down.
            };

            if new_enabled && server.is_none() {
                let mut s = ControlServer::new(Arc::clone(&registry));
                s.start(&host);
                server = Some(s);
            } else if !new_enabled && let Some(mut s) = server.take() {
                s.stop();
            }
        }

        // Final cleanup on exit.
        if let Some(mut s) = server.take() {
            s.stop();
        }
    });
}

#[cfg(test)]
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

#[cfg(test)]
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

        let listener = bind_restricted(&path, restrict_to_owner).expect("socket opens");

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

        let _listener = bind_restricted(&path, |private| {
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
    async fn a_failed_rename_removes_the_socket_and_its_private_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("control.sock");
        std::fs::create_dir(&path).expect("directory in the socket's place");
        std::fs::write(path.join("keep"), "kept").expect("file in that directory");

        bind_restricted(&path, restrict_to_owner).expect_err("rename onto a directory fails");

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

        let _listener = bind_restricted(&path, restrict_to_owner).expect("socket opens");

        assert_eq!(entries(dir.path()), vec!["control.sock"]);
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

#[cfg(test)]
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
            "show", "hide", "toggle", "dismiss", "query", "status", "windows", "info", "snapshot",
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
    fn an_unknown_method_is_not_found() {
        let host = MockControlHost::default();

        let response = dispatch(r#"{"jsonrpc":"2.0","id":4,"method":"explode"}"#, &host);

        assert_eq!(response["error"]["code"], -32601);
        assert_eq!(response["error"]["message"], "Method not found: explode");
        assert!(host.calls().is_empty());
    }
}

#[cfg(test)]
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
        server.start(&as_host);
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
