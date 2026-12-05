// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::net::UnixListener as StdListener;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::host::testing::MockControlHost;
use super::*;

fn server(socket: &std::path::Path, recheck: Duration) -> (ControlServer, Arc<dyn ControlHost>) {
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

/// The server's tick that finds the socket gone prepares the directory
/// and binds again. The directory is removed while that tick waits in
/// the host's preparation, so the removal is complete before the rebind
/// recreates anything. Removing it with a tick free to run lets the
/// rebind put a file into the directory the removal is still emptying,
/// and the final `rmdir` fails with "Directory not empty".
#[tokio::test]
async fn a_missing_socket_prepares_the_directory_before_it_is_bound_again() {
    use std::sync::mpsc::channel;

    let dir = tempfile::tempdir().expect("temp dir");
    let short = dir.path().join("short");
    let socket = short.join("control.sock");
    let (mut server, host) = server_with_mock(&socket, Duration::from_millis(20));
    *host.prepare_creates.lock().expect("not poisoned") = Some(short.clone());
    server
        .start(&(host.clone() as Arc<dyn ControlHost>))
        .expect("starts");
    let before = prepare_calls(&host);

    // The hook holds the first preparation after the start, which is the
    // rebind's, until the directory is gone.
    let (entered_tx, entered_rx) = channel::<()>();
    let (release_tx, release_rx) = channel::<()>();
    let release_rx = std::sync::Mutex::new(release_rx);
    let first = std::sync::atomic::AtomicBool::new(true);
    *host.prepare_hook.lock().expect("not poisoned") = Some(Arc::new(move || {
        if !first.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        entered_tx.send(()).expect("the test waits for it");
        release_rx
            .lock()
            .expect("not poisoned")
            .recv_timeout(Duration::from_secs(10))
            .expect("the test releases the rebind");
    }));

    // The socket goes first, so the tick has a reason to rebind. The
    // directory goes only once the tick is held in the preparation.
    std::fs::remove_file(&socket).expect("the file goes");
    entered_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the server starts to rebind");
    std::fs::remove_dir(&short).expect("the directory goes");
    release_tx.send(()).expect("the rebind waits for it");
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
        torchsnap_base::best_effort::remove_file(&socket);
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
    let (_listener, reported) = bind_restricted_with(socket, restrict_to_owner, |private, path| {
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
