// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::*;
use crate::handlers;
use crate::host::testing::MockControlHost;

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
    torchsnap_base::best_effort::discard(
        writer
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"status\"}\n")
            .await,
        "a client that went away needs no reply",
    );
    let mut line = String::new();
    torchsnap_base::best_effort::discard(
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
