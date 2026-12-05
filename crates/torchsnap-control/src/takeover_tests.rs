// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::net::UnixListener as StdListener;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::host::testing::MockControlHost;
use super::*;

fn server(socket: &std::path::Path) -> (ControlServer, Arc<dyn ControlHost>) {
    let host = Arc::new(MockControlHost::default());
    *host.socket.lock().expect("not poisoned") = Some(socket.to_path_buf());
    let mut registry = HandlerRegistry::new();
    handlers::register_all(&mut registry);
    (ControlServer::new(Arc::new(registry)), host)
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

// The single-instance guard has decided this process is the primary,
// so a socket with a live listener belongs to a predecessor on its way
// out (an update restarts the app while the old one quits).
#[tokio::test]
async fn a_socket_a_live_predecessor_still_holds_is_taken_over() {
    let dir = tempfile::tempdir().expect("temp dir");
    let socket = dir.path().join("control.sock");
    let _predecessor = StdListener::bind(&socket).expect("predecessor binds");
    let (mut server, host) = server(&socket);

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
    let (mut server, host) = server(&socket);
    server.start(&host).expect("starts");

    server.stop();

    assert!(!socket.exists());
}

#[tokio::test]
async fn a_dropped_server_removes_its_socket() {
    let dir = tempfile::tempdir().expect("temp dir");
    let socket = dir.path().join("control.sock");
    let (mut server, host) = server(&socket);
    server.start(&host).expect("starts");

    drop(server);

    for _ in 0..200 {
        if !socket.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the socket file stayed after the server was dropped");
}

#[tokio::test]
async fn stop_keeps_a_socket_another_process_bound_in_the_meantime() {
    let dir = tempfile::tempdir().expect("temp dir");
    let socket = dir.path().join("control.sock");
    let (mut server, host) = server(&socket);
    server.start(&host).expect("starts");
    std::fs::remove_file(&socket).expect("a successor removes ours");
    let _successor = StdListener::bind(&socket).expect("and binds its own");

    server.stop();

    assert!(socket.exists());
}

/// A server over a mock host that a test can tell what to do when the
/// server prepares the socket directory.
fn server_with_mock(socket: &std::path::Path) -> (ControlServer, Arc<MockControlHost>) {
    let host = Arc::new(MockControlHost::default());
    *host.socket.lock().expect("not poisoned") = Some(socket.to_path_buf());
    let mut registry = HandlerRegistry::new();
    handlers::register_all(&mut registry);
    (ControlServer::new(Arc::new(registry)), host)
}

fn prepare_calls(host: &MockControlHost) -> usize {
    host.prepare_calls.load(std::sync::atomic::Ordering::SeqCst)
}

#[tokio::test]
async fn starting_prepares_the_socket_directory_before_binding() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("short");
    let socket = missing.join("control.sock");
    let (mut server, host) = server_with_mock(&socket);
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
    let (mut server, host) = server_with_mock(&socket);
    host.prepare_failures
        .store(1, std::sync::atomic::Ordering::SeqCst);

    let error = server
        .start(&(host.clone() as Arc<dyn ControlHost>))
        .expect_err("start fails");

    assert!(error.to_string().contains("refused"), "{error}");
    assert!(!socket.exists());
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
    let (mut server, host) = server(&socket);

    let error = server.start(&host).expect_err("no directory to bind in");

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}
