// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::mpsc;

use super::*;
use crate::error_summary::{chain, find_source};

const UID: u32 = 501;

/// A fresh directory under `/tmp`, whose path leaves room for a socket.
/// Not `std::env::temp_dir`: on macOS its path is long.
fn short_tmp() -> tempfile::TempDir {
    tempfile::tempdir_in("/tmp").expect("tmp is writable")
}

fn quick() -> Timing {
    Timing {
        retry_window: Duration::from_millis(600),
        ping_wait: Duration::from_millis(150),
        poll: Duration::from_millis(10),
    }
}

fn instance(run_dir: &Path) -> UnixSingleInstance {
    UnixSingleInstance::new(run_dir.to_owned(), quick())
}

fn endpoint(run_dir: &Path) -> PathBuf {
    run_dir.join(ENDPOINT_FILE)
}

fn launch(args: &[&str]) -> ForwardedLaunch {
    ForwardedLaunch {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: PathBuf::from("/work"),
    }
}

/// The next delivered launch, within two seconds.
#[expect(
    clippy::disallowed_methods,
    reason = "a test thread waits for another thread's delivery, bounded by a deadline"
)]
fn next(received: &mpsc::Receiver<ForwardedLaunch>) -> ForwardedLaunch {
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("a launch is delivered")
}

fn collecting(instance: &UnixSingleInstance) -> mpsc::Receiver<ForwardedLaunch> {
    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    instance.attach(Arc::new(move |launch| {
        sender
            .lock()
            .expect("the test owns the lock")
            .send(launch)
            .expect("the test reads");
    }));
    receiver
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("exists").mode() & 0o777
}

// ---------- the run directory ----------

#[test]
fn a_profile_keeps_its_sockets_in_its_own_run_directory() {
    let dir = run_dir(
        Some(Path::new("/tmp/ts-profile.abc")),
        Some(Path::new("/run/user/1000")),
        Path::new("/home/a/.local/share/app.torchsnap"),
    )
    .expect("an absolute profile");

    assert_eq!(dir, Path::new("/tmp/ts-profile.abc/run"));
}

#[test]
fn a_relative_or_empty_profile_is_refused_by_name() {
    for profile in ["ts-profile.abc", ""] {
        let error = run_dir(Some(Path::new(profile)), None, Path::new("/d"))
            .expect_err("a profile must be absolute");

        let message = format!("{error:#}");
        assert!(message.contains("TORCHSNAP_PROFILE_DIR"), "{message}");
        assert!(message.contains(&format!("{profile:?}")), "{message}");
    }
}

#[test]
fn a_runtime_directory_holds_the_run_directory_of_the_app() {
    let dir = run_dir(
        None,
        Some(Path::new("/run/user/1000")),
        Path::new("/home/a/.local/share/app.torchsnap"),
    )
    .expect("no profile");

    assert_eq!(dir, Path::new("/run/user/1000/app.torchsnap"));
}

#[test]
fn without_a_runtime_directory_the_run_directory_is_in_the_app_data_directory() {
    let dir = run_dir(
        None,
        None,
        Path::new("/Users/a/Library/Application Support/app.torchsnap"),
    )
    .expect("no profile");

    assert_eq!(
        dir,
        Path::new("/Users/a/Library/Application Support/app.torchsnap/run")
    );
}

#[test]
fn the_control_socket_shares_the_run_directory_of_the_endpoint() {
    let dir = short_tmp();

    let control = instance(dir.path()).control_socket();

    assert_eq!(control, dir.path().join("control.sock"));
    assert_eq!(control.parent(), endpoint(dir.path()).parent());
}

#[test]
fn the_longest_accepted_socket_path_binds() {
    let dir = short_tmp();
    let fill = MAX_SOCKET_PATH_BYTES - dir.path().as_os_str().len() - 1;
    let longest = dir.path().join("s".repeat(fill));
    assert_eq!(longest.as_os_str().len(), MAX_SOCKET_PATH_BYTES);

    check_socket_path(&longest).expect("the path fits");
    UnixListener::bind(&longest).expect("the system accepts the path");
}

#[test]
fn a_socket_path_one_byte_too_long_is_refused_with_its_length_and_the_limit() {
    let path = PathBuf::from(format!("/{}", "s".repeat(MAX_SOCKET_PATH_BYTES)));

    let error = check_socket_path(&path).expect_err("the path does not fit");

    let message = format!("{error:#}");
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(
        message.contains(&format!("{} bytes", MAX_SOCKET_PATH_BYTES + 1)),
        "{message}"
    );
    assert!(
        message.contains(&MAX_SOCKET_PATH_BYTES.to_string()),
        "{message}"
    );
}

#[test]
fn a_run_directory_too_long_for_its_sockets_stops_the_start_before_anything_is_created() {
    let dir = short_tmp();
    let run = dir.path().join("r".repeat(MAX_SOCKET_PATH_BYTES));

    let error = instance(&run)
        .acquire()
        .expect_err("the endpoint path does not fit");

    assert!(
        matches!(
            error,
            PlatformError::Failed {
                operation: "SingleInstance::acquire",
                ..
            }
        ),
        "{error}"
    );
    assert!(chain(&error).contains("bytes long"), "{}", chain(&error));
    assert!(!run.exists(), "the run directory was created");
}

#[test]
fn the_run_directory_is_created_private_and_its_missing_parents_as_usual() {
    let dir = short_tmp();
    let app_data = dir.path().join("app.torchsnap");
    let run = app_data.join("run");
    let usual = {
        let probe = dir.path().join("probe");
        fs::create_dir(&probe).expect("creates");
        mode_of(&probe)
    };

    instance(&run).acquire().expect("acquires");

    assert_eq!(mode_of(&run), 0o700);
    assert_eq!(mode_of(&app_data), usual);
}

#[test]
fn an_existing_run_directory_keeps_its_mode() {
    let dir = short_tmp();
    let run = dir.path().join("run");
    fs::create_dir(&run).expect("creates");
    fs::set_permissions(&run, Permissions::from_mode(0o755)).expect("chmod");

    instance(&run).acquire().expect("acquires");

    assert_eq!(mode_of(&run), 0o755);
}

#[test]
fn a_run_directory_that_cannot_be_created_keeps_the_os_error_as_its_source() {
    let dir = short_tmp();
    let file = dir.path().join("a-file");
    fs::write(&file, "not a directory").expect("writes");

    let error = instance(&file.join("run"))
        .acquire()
        .expect_err("a file cannot hold a directory");

    assert!(
        find_source::<io::Error>(&error).is_some(),
        "{}",
        chain(&error)
    );
    assert!(chain(&error).contains("create"), "{}", chain(&error));
}

#[test]
fn the_endpoint_is_private_to_the_user() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");

    assert_eq!(mode_of(&endpoint(dir.path())), 0o600);
}

// ---------- protocol ----------

#[test]
fn the_first_process_is_primary_and_the_second_secondary() {
    let dir = short_tmp();
    let first = instance(dir.path());
    let second = instance(dir.path());

    assert_eq!(
        first.acquire().expect("first acquires"),
        InstanceRole::Primary
    );
    assert_eq!(
        second.acquire().expect("second acquires"),
        InstanceRole::Secondary
    );
}

#[test]
fn release_removes_the_endpoint_so_the_next_start_is_primary_at_once() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("primary acquires");
    assert!(endpoint(dir.path()).exists());

    primary.release().expect("releases");
    primary.release().expect("a second release does nothing");

    assert!(!endpoint(dir.path()).exists());
    let next = instance(dir.path());
    assert_eq!(next.acquire().expect("acquires"), InstanceRole::Primary);
}

#[test]
fn a_forwarded_launch_reaches_the_primarys_sink_with_args_and_cwd() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("primary acquires");
    let received = collecting(&primary);

    instance(dir.path())
        .forward(&launch(&["a.tgz", "b.tgz"]))
        .expect("forwards");

    assert_eq!(next(&received), launch(&["a.tgz", "b.tgz"]));
}

#[test]
fn launches_before_the_sink_attaches_are_delivered_in_order_on_attach() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("primary acquires");

    let second = instance(dir.path());
    second.forward(&launch(&["one"])).expect("forwards");
    second.forward(&launch(&["two"])).expect("forwards");
    let received = collecting(&primary);

    assert_eq!(received.try_recv().expect("buffered"), launch(&["one"]));
    assert_eq!(received.try_recv().expect("buffered"), launch(&["two"]));
}

#[test]
fn a_stale_socket_file_is_taken_over() {
    let dir = short_tmp();
    // A socket file nobody listens on, as a killed process leaves it.
    drop(UnixListener::bind(endpoint(dir.path())).expect("binds"));
    assert!(endpoint(dir.path()).exists());

    let fresh = instance(dir.path());
    assert_eq!(fresh.acquire().expect("takes over"), InstanceRole::Primary);
    let second = instance(dir.path());
    assert_eq!(
        second.acquire().expect("sees the new primary"),
        InstanceRole::Secondary
    );
}

#[test]
fn a_predecessor_that_never_answers_is_taken_over_after_the_retry_window() {
    let dir = short_tmp();
    // The fake predecessor listens and accepts nothing, like a
    // wedged process.
    let predecessor = UnixListener::bind(endpoint(dir.path())).expect("binds");

    let started = Instant::now();
    let fresh = instance(dir.path());
    assert_eq!(fresh.acquire().expect("takes over"), InstanceRole::Primary);
    assert!(started.elapsed() >= quick().retry_window);
    drop(predecessor);
}

#[test]
fn a_predecessor_that_answers_late_is_waited_for() {
    let dir = short_tmp();
    let predecessor = UnixListener::bind(endpoint(dir.path())).expect("binds");
    // Answers the second ping only: the first one times out while the
    // predecessor is "busy".
    let answerer = thread::spawn(move || {
        let (first, _) = predecessor.accept().expect("first ping");
        let (mut second, _) = predecessor.accept().expect("second ping");
        drop(first);
        read_line(&second).expect("reads the ping");
        second.write_all(b"ok\n").expect("answers");
    });

    let second = instance(dir.path());
    assert_eq!(second.acquire().expect("waits"), InstanceRole::Secondary);
    answerer.join().expect("answerer finishes");
}

#[test]
fn a_lock_file_that_cannot_be_created_keeps_the_os_error_as_its_source() {
    let dir = short_tmp();
    // A directory sits where the lock file belongs, so creating the
    // file fails after the run directory is fine.
    fs::create_dir(dir.path().join(LOCK_FILE)).expect("creates");

    let error = instance(dir.path())
        .acquire()
        .expect_err("a directory is not a lock file");

    assert!(
        find_source::<io::Error>(&error).is_some(),
        "{}",
        chain(&error)
    );
    assert!(chain(&error).contains("lock file"), "{}", chain(&error));
}

#[test]
fn forwarding_without_a_primary_fails_after_the_retry_window() {
    let dir = short_tmp();
    let started = Instant::now();
    let error = instance(dir.path())
        .forward(&launch(&["x"]))
        .expect_err("nobody listens");
    assert!(started.elapsed() >= quick().retry_window);
    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: "SingleInstance::forward",
            ..
        }
    ));
    assert!(
        find_source::<io::Error>(&error).is_some(),
        "the OS error is a source: {}",
        chain(&error)
    );
}

#[test]
fn a_primary_that_replies_nonsense_is_named_in_the_error() {
    let dir = short_tmp();
    let listener = UnixListener::bind(endpoint(dir.path())).expect("binds");
    let primary = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accepts");
        read_line(&stream).expect("reads the request");
        (&stream).write_all(b"huh\n").expect("answers");
    });

    let error = instance(dir.path())
        .forward(&launch(&["x"]))
        .expect_err("the reply is not ok");
    primary.join().expect("primary finishes");

    assert!(
        chain(&error).contains("the primary replied \"huh\""),
        "{}",
        chain(&error)
    );
}

#[test]
fn dropping_the_primary_removes_its_endpoint() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");
    assert!(endpoint(dir.path()).exists());
    drop(primary);
    assert!(!endpoint(dir.path()).exists());
}

/// What a successor does that found the primary silent: it removes
/// the socket file and binds its own at the same path. The listener
/// does not block, so the test can ask whether anyone connected.
fn take_over(endpoint: &Path) -> UnixListener {
    fs::remove_file(endpoint).expect("the successor removes the old file");
    let listener = UnixListener::bind(endpoint).expect("the successor binds its own");
    listener
        .set_nonblocking(true)
        .expect("the listener can stop blocking");
    listener
}

/// The successor's socket is still at the path and nobody connected
/// to it.
fn assert_untouched(endpoint: &Path, successor: &UnixListener, id: Option<(u64, u64)>) {
    assert!(endpoint.exists(), "the successor's endpoint was removed");
    assert_eq!(file_id(endpoint), id, "the endpoint is another file");
    let accepted = successor.accept();
    assert!(
        matches!(&accepted, Err(error) if error.kind() == io::ErrorKind::WouldBlock),
        "the successor got a connection: {accepted:?}"
    );
}

#[test]
fn release_leaves_the_endpoint_of_a_successor_that_took_the_path_over() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");
    let successor = take_over(&endpoint(dir.path()));
    let id = file_id(&endpoint(dir.path()));

    primary.release().expect("releases");

    assert_untouched(&endpoint(dir.path()), &successor, id);
}

#[test]
fn dropping_a_primary_leaves_the_endpoint_of_a_successor_that_took_the_path_over() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");
    let successor = take_over(&endpoint(dir.path()));
    let id = file_id(&endpoint(dir.path()));

    drop(primary);

    assert_untouched(&endpoint(dir.path()), &successor, id);
}

// ---------- peer check ----------

fn euid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

#[test]
fn a_primary_of_another_user_gets_no_request() {
    let dir = short_tmp();
    let listener = UnixListener::bind(endpoint(dir.path())).expect("binds");

    let error = exchange(
        &endpoint(dir.path()),
        &Request::Ping,
        Duration::from_millis(500),
        euid().wrapping_add(1),
    )
    .expect_err("a primary of another user is refused");

    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
    let (accepted, _) = listener
        .accept()
        .expect("the connection waits in the backlog");
    assert_eq!(
        read_line(&accepted).expect("reads"),
        "",
        "the request was sent"
    );
}

#[test]
fn forwarding_to_a_primary_of_another_user_names_both_users() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");
    let (sink, received) = mpsc::channel();
    primary.attach(Arc::new(move |launch| {
        sink.send(launch).expect("the test listens");
    }));
    let mut second = instance(dir.path());
    second.owner = euid().wrapping_add(1);

    let error = second
        .forward_launch(&launch(&["--open"]))
        .expect_err("the primary is of another user");

    let message = format!("{error:#}");
    let expected = format!(
        "the primary runs as user {}, this process as {}",
        euid(),
        euid().wrapping_add(1)
    );
    assert!(message.contains(&expected), "{message}");
    assert!(
        received.try_recv().is_err(),
        "the launch reached the primary"
    );
}

#[test]
fn a_primary_of_another_user_is_taken_over_on_the_probe_path_after_the_retry_window() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");
    let mut second = instance(dir.path());
    second.owner = euid().wrapping_add(1);

    // The probe cannot talk to a socket of another user, so it counts
    // as silent and the retry window ends in a takeover.
    let role = second.acquire().expect("acquires after the window");

    assert!(matches!(role, InstanceRole::Primary));
}

#[test]
fn a_primary_of_the_same_user_is_served() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");

    let reply = exchange(
        &endpoint(dir.path()),
        &Request::Ping,
        Duration::from_millis(500),
        euid(),
    )
    .expect("the primary answers");

    assert_eq!(reply, REPLY_OK);
}

#[test]
fn a_peer_of_the_primarys_own_user_is_admitted() {
    check_peer(Ok(UID), UID).expect("the primary's own user is admitted");
}

#[test]
fn a_peer_of_another_user_is_refused_and_both_uids_are_named() {
    let reason = check_peer(Ok(0), UID)
        .expect_err("another user is refused")
        .to_string();

    assert!(reason.contains(" 0 "), "{reason}");
    assert!(reason.contains("501"), "{reason}");
}

#[test]
fn a_peer_whose_credentials_cannot_be_read_is_refused() {
    let reason = check_peer(Err(io::Error::other("no credentials")), UID)
        .expect_err("unknown peer is refused");

    assert!(reason.downcast_ref::<io::Error>().is_some(), "{reason:#}");
    assert!(
        format!("{reason:#}").contains("no credentials"),
        "{reason:#}"
    );
}

#[test]
fn the_peer_uid_is_the_effective_uid_of_the_connecting_process() {
    let dir = short_tmp();
    let path = dir.path().join("peer.sock");
    let listener = UnixListener::bind(&path).expect("binds");
    let _client = UnixStream::connect(&path).expect("connects");
    let (server_side, _) = listener.accept().expect("accepts");

    assert_eq!(peer_uid(&server_side).expect("credentials"), euid());
}

// The test process cannot connect as another user, so the primary is
// told to serve a uid that is not the test's.
#[test]
fn a_connection_from_another_user_is_closed_without_reading_a_request() {
    let dir = short_tmp();
    let mut primary = instance(dir.path());
    primary.owner = euid().wrapping_add(1);
    primary.acquire().expect("primary acquires");
    let received = collecting(&primary);

    instance(dir.path())
        .forward(&launch(&["refused"]))
        .expect_err("the primary does not answer");

    assert!(received.try_recv().is_err(), "a launch was delivered");
}

#[test]
fn garbage_on_the_socket_does_not_stop_the_primary() {
    let dir = short_tmp();
    let primary = instance(dir.path());
    primary.acquire().expect("acquires");
    let received = collecting(&primary);

    let mut stream = UnixStream::connect(endpoint(dir.path())).expect("connects");
    stream.write_all(b"not json\n").expect("writes");
    drop(stream);
    instance(dir.path())
        .forward(&launch(&["still-works"]))
        .expect("forwards");

    assert_eq!(next(&received), launch(&["still-works"]));
}
