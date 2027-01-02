// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::*;
use crate::host::testing::MockControlHost;
use torchsnap_base::settings::keys::ControlChannelEnabled;
use torchsnap_base::settings::{Durability, FileSettingsStore};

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

/// Reads what the server sends next on `reader`, or `None` once it closed
/// the connection.
async fn next_line(reader: &mut BufReader<tokio::net::unix::OwnedReadHalf>) -> Option<String> {
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line))
        .await
        .expect("the server answers or closes the connection");
    // A closed connection reads as its end, or as a reset when bytes the
    // server never read were still on it.
    read.is_ok_and(|bytes| bytes > 0).then_some(line)
}

/// Turning the switch off ends the connections it opened too, so a client
/// that is already connected cannot go on sending commands.
#[tokio::test]
async fn stop_disconnects_a_connected_client() {
    let dir = tempfile::tempdir().expect("temp dir");
    let socket = dir.path().join("control.sock");
    let host = Arc::new(MockControlHost::default());
    *host.socket.lock().expect("not poisoned") = Some(socket.clone());
    let as_host: Arc<dyn ControlHost> = host.clone();
    let mut registry = HandlerRegistry::new();
    handlers::register_all(&mut registry);
    let mut server = ControlServer::new(Arc::new(registry));
    server.start(&as_host).expect("server starts");
    let stream = tokio::net::UnixStream::connect(&socket)
        .await
        .expect("server is listening");
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let request = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"status\"}\n";
    writer.write_all(request).await.expect("request is sent");
    assert!(
        next_line(&mut reader).await.is_some(),
        "the client is served"
    );

    server.stop();
    torchsnap_base::best_effort::discard(
        writer.write_all(request).await,
        "the server may have closed the connection already",
    );

    assert_eq!(next_line(&mut reader).await, None);
    assert_eq!(
        host.calls(),
        vec!["status"],
        "no command ran after the stop"
    );
}

#[tokio::test]
async fn the_reactor_opens_the_socket_when_the_setting_turns_on_and_closes_it_when_off() {
    let dir = tempfile::tempdir().expect("temp dir");
    let socket = dir.path().join("control.sock");
    let host = Arc::new(MockControlHost::default());
    *host.socket.lock().expect("not poisoned") = Some(socket.clone());
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    let notifier = Arc::new(SettingsNotifier::new());

    start_control_server_reactor(host, &notifier, &store);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!socket.exists(), "the channel is off by default");

    notifier.notify("control_channel.enabled", json!(true));
    wait_for(&socket, true).await;
    let response = call(&socket, r#"{"jsonrpc":"2.0","id":9,"method":"windows"}"#).await;
    assert_eq!(response["result"], json!({"windows": []}));

    notifier.notify("control_channel.enabled", json!(false));
    wait_for(&socket, false).await;
}

#[tokio::test]
async fn the_handle_stops_the_server_and_removes_its_socket() {
    let dir = tempfile::tempdir().expect("temp dir");
    let socket = dir.path().join("control.sock");
    let host = Arc::new(MockControlHost::default());
    *host.socket.lock().expect("not poisoned") = Some(socket.clone());
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    store.set("control_channel.enabled", json!(true));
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
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    store.set("control_channel.enabled", json!(true));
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
    let watch = notifier.watch_with_initial::<ControlChannelEnabled>(json!(enabled));
    for change in changes {
        notifier.notify("control_channel.enabled", json!(change));
    }
    let task = torchsnap_base::runtime::spawn(run_reactor(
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
    host.socket_path_calls
        .load(std::sync::atomic::Ordering::SeqCst)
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
    let watch = notifier.watch_with_initial::<ControlChannelEnabled>(json!(true));
    let handle = ControlHandle::new();
    let task = torchsnap_base::runtime::spawn(run_reactor(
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
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    store.set("control_channel.enabled", json!(true));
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
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    store.set("control_channel.enabled", json!(true));
    let notifier = Arc::new(SettingsNotifier::new());

    start_control_server_reactor(host, &notifier, &store);

    wait_for(&socket, true).await;
}
