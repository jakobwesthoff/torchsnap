// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::mpsc;

use super::*;
use crate::error_summary::{chain, find_source};
use torchsnap_test_support::log_capture::capture;

/// `prepare_dir` compares against the owner of the test
/// directories, which is the user running the tests.
fn uid() -> u32 {
    // SAFETY: `getuid` has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

const UID: u32 = 501;

/// A fresh directory under `/tmp` that only this user can enter, the
/// way `prepare_dir` demands it. Not `std::env::temp_dir`:
/// its path is too long for a socket.
fn private_tmp() -> tempfile::TempDir {
    let dir = tempfile::tempdir_in("/tmp").expect("tmp is writable");
    fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).expect("owner can chmod");
    dir
}

fn quick() -> Timing {
    Timing {
        retry_window: Duration::from_millis(600),
        ping_wait: Duration::from_millis(150),
        poll: Duration::from_millis(10),
    }
}

/// A socket in a directory of the shared `/tmp` kind, which gets the
/// private-directory check.
fn shared(path: &Path) -> SocketLocation {
    SocketLocation {
        path: path.to_owned(),
        home: SocketHome::SharedTmp,
    }
}

fn instance(endpoint: &Path) -> MacSingleInstance {
    MacSingleInstance::new(shared(endpoint), uid(), quick())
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

fn collecting(instance: &MacSingleInstance) -> mpsc::Receiver<ForwardedLaunch> {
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

// ---------- endpoint location ----------

#[test]
fn the_endpoint_lives_in_the_data_directory() {
    let path = endpoint_path(
        None,
        Path::new("/Users/a/Library/Application Support/app.torchsnap"),
        UID,
    );
    assert_eq!(
        path,
        Path::new("/Users/a/Library/Application Support/app.torchsnap/single-instance.sock")
    );
}

/// A user temp directory of exactly `len` bytes, as `confstr` returns
/// it (with a trailing slash) or without one.
fn temp_dir_of(len: usize, trailing_slash: bool) -> PathBuf {
    let slash = usize::from(trailing_slash);
    let name = "a".repeat(len - slash - 1);
    PathBuf::from(format!("/{name}{}", if trailing_slash { "/" } else { "" }))
}

#[test]
fn a_profile_override_moves_the_endpoint_below_the_users_temp_directory() {
    let profile = Path::new(
        "/private/var/folders/zz/zyxwvutsrqponmlkjihgfedcba/T/a-rather-long-test-profile-name/profile",
    );
    let path = endpoint_path(Some(profile), Path::new("/ignored"), UID);
    let user_temp = user_temp_dir().expect("macOS has a user temp directory");
    let dir = path.parent().expect("the endpoint has a directory");
    assert_eq!(dir.parent(), Some(user_temp.as_path()), "{path:?}");
    let name = dir.file_name().and_then(|n| n.to_str()).expect("a name");
    assert!(
        name.strip_prefix("ts-")
            .is_some_and(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())),
        "{name}"
    );
    assert!(path.as_os_str().len() <= MAX_SOCKET_PATH_BYTES);
    assert_eq!(
        path.file_name().and_then(|n| n.to_str()),
        Some("single-instance.sock")
    );
}

#[test]
fn the_control_socket_fits_below_the_real_user_temp_directory() {
    let control = socket_path(
        Some(Path::new("/p/a")),
        Path::new("/d"),
        UID,
        "control.sock",
    );
    let user_temp = user_temp_dir().expect("macOS has a user temp directory");
    assert!(control.starts_with(&user_temp), "{control:?}");
    assert!(
        control.as_os_str().len() <= MAX_SOCKET_PATH_BYTES,
        "{control:?}"
    );
}

#[test]
fn the_home_of_a_socket_names_where_its_directory_lies() {
    let temp = temp_dir_of(30, true);
    let data = Path::new("/Users/a/Library/Application Support/app.torchsnap");
    let long_data = PathBuf::from(format!("/Users/{}/x", "y".repeat(90)));
    let cases = [
        (
            Some(temp.as_path()),
            Some(Path::new("/p/a")),
            data,
            SocketHome::UserTemp,
        ),
        (None, Some(Path::new("/p/a")), data, SocketHome::SharedTmp),
        (Some(temp.as_path()), None, data, SocketHome::DataDir),
        (
            Some(temp.as_path()),
            None,
            long_data.as_path(),
            SocketHome::UserTemp,
        ),
    ];
    for (user_temp, profile, data_dir, expected) in cases {
        let location = socket_location_in(user_temp, profile, data_dir, UID, "control.sock");
        assert_eq!(location.home, expected, "{location:?}");
    }
}

#[test]
fn without_a_user_temp_directory_the_short_directory_is_in_tmp() {
    let path = socket_location_in(
        None,
        Some(Path::new("/p/a")),
        Path::new("/d"),
        UID,
        "control.sock",
    )
    .path;
    assert!(
        path.to_string_lossy().starts_with("/tmp/torchsnap-501-"),
        "{path:?}"
    );
}

#[test]
fn a_user_temp_directory_of_the_largest_size_is_used_for_both_sockets() {
    for (len, slash) in [(71, true), (70, false)] {
        let temp = temp_dir_of(len, slash);
        for file in ["single-instance.sock", "control.sock"] {
            let path = socket_location_in(
                Some(&temp),
                Some(Path::new("/p/a")),
                Path::new("/d"),
                UID,
                file,
            )
            .path;
            assert!(path.starts_with(&temp), "{len} {slash} {path:?}");
            assert!(path.as_os_str().len() <= MAX_SOCKET_PATH_BYTES, "{path:?}");
        }
    }
}

#[test]
fn a_user_temp_directory_one_byte_too_long_sends_both_sockets_to_tmp() {
    for (len, slash) in [(72, true), (71, false)] {
        let temp = temp_dir_of(len, slash);
        for file in ["single-instance.sock", "control.sock"] {
            let path = socket_location_in(
                Some(&temp),
                Some(Path::new("/p/a")),
                Path::new("/d"),
                UID,
                file,
            )
            .path;
            assert!(
                path.to_string_lossy().starts_with("/tmp/torchsnap-501-"),
                "{len} {slash} {path:?}"
            );
        }
    }
}

#[test]
fn two_profiles_get_two_endpoints_and_one_profile_always_the_same() {
    let a = endpoint_path(Some(Path::new("/p/a")), Path::new("/d"), UID);
    let b = endpoint_path(Some(Path::new("/p/b")), Path::new("/d"), UID);
    assert_ne!(a, b);
    assert_eq!(
        a,
        endpoint_path(Some(Path::new("/p/a")), Path::new("/d"), UID)
    );
}

#[test]
fn a_data_directory_too_long_for_a_socket_moves_to_the_users_temp_directory() {
    let long = PathBuf::from(format!("/Users/{}/app.torchsnap", "x".repeat(90)));
    let path = endpoint_path(None, &long, UID);
    let user_temp = user_temp_dir().expect("macOS has a user temp directory");
    assert!(path.starts_with(&user_temp), "{path:?}");
}

#[test]
fn the_endpoint_never_is_the_tauri_plugins_socket() {
    for profile in [None, Some(Path::new("/p"))] {
        let path = endpoint_path(profile, Path::new("/d"), UID);
        assert_ne!(path, Path::new("/tmp/app_torchsnap_si.sock"));
    }
}

// ---------- sockets of other files ----------

#[test]
fn a_control_socket_shares_the_directory_of_the_endpoint_under_a_profile() {
    let profile = Path::new("/p/a");
    let endpoint = endpoint_path(Some(profile), Path::new("/d"), UID);

    let control = socket_path(Some(profile), Path::new("/d"), UID, "control.sock");

    assert_eq!(control.parent(), endpoint.parent());
    assert_eq!(
        control.file_name().and_then(|n| n.to_str()),
        Some("control.sock")
    );
}

#[test]
fn a_control_socket_lives_in_the_data_directory_when_it_fits() {
    let control = socket_path(None, Path::new("/d/app"), UID, "control.sock");

    assert_eq!(control, Path::new("/d/app/control.sock"));
}

// The control socket is shorter than the endpoint, so a data directory
// can fit one and not the other.
#[test]
fn a_data_directory_that_fits_the_control_socket_but_not_the_endpoint_splits_them() {
    let control_len = "/control.sock".len();
    let fill = MAX_SOCKET_PATH_BYTES - control_len - "/Users/".len();
    let data_dir = PathBuf::from(format!("/Users/{}", "x".repeat(fill)));
    assert_eq!(
        data_dir.join("control.sock").as_os_str().len(),
        MAX_SOCKET_PATH_BYTES
    );

    let control = socket_path(None, &data_dir, UID, "control.sock");
    let endpoint = endpoint_path(None, &data_dir, UID);

    assert_eq!(control, data_dir.join("control.sock"));
    let user_temp = user_temp_dir().expect("macOS has a user temp directory");
    assert!(endpoint.starts_with(&user_temp), "{endpoint:?}");
}

#[test]
fn a_control_socket_path_one_byte_over_the_limit_moves_to_the_users_temp_directory() {
    let fill = MAX_SOCKET_PATH_BYTES - "/control.sock".len() - "/Users/".len() + 1;
    let data_dir = PathBuf::from(format!("/Users/{}", "x".repeat(fill)));

    let control = socket_path(None, &data_dir, UID, "control.sock");

    let user_temp = user_temp_dir().expect("macOS has a user temp directory");
    assert!(control.starts_with(&user_temp), "{control:?}");
}

#[test]
fn preparing_a_socket_directory_names_the_operation_that_failed() {
    let open_dir = private_tmp();
    std::fs::set_permissions(open_dir.path(), Permissions::from_mode(0o755))
        .expect("the test owns the directory");

    let error = prepare_socket_dir(&shared(&open_dir.path().join("control.sock")))
        .expect_err("a directory others can enter is refused");

    assert!(
        matches!(
            error,
            PlatformError::Failed {
                operation: "ControlServer::prepare_socket",
                ..
            }
        ),
        "{error}"
    );
}

// ---------- protocol ----------

#[test]
fn the_first_process_is_primary_and_the_second_secondary() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let first = instance(&endpoint);
    let second = instance(&endpoint);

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
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("primary acquires");
    assert!(endpoint.exists());

    primary.release().expect("releases");
    primary.release().expect("a second release does nothing");

    assert!(!endpoint.exists());
    let next = instance(&endpoint);
    assert_eq!(next.acquire().expect("acquires"), InstanceRole::Primary);
}

#[test]
fn a_forwarded_launch_reaches_the_primarys_sink_with_args_and_cwd() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("primary acquires");
    let received = collecting(&primary);

    let second = instance(&endpoint);
    second
        .forward(&launch(&["a.tgz", "b.tgz"]))
        .expect("forwards");

    let got = next(&received);
    assert_eq!(got, launch(&["a.tgz", "b.tgz"]));
}

#[test]
fn launches_before_the_sink_attaches_are_delivered_in_order_on_attach() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("primary acquires");

    let second = instance(&endpoint);
    second.forward(&launch(&["one"])).expect("forwards");
    second.forward(&launch(&["two"])).expect("forwards");
    let received = collecting(&primary);

    assert_eq!(received.try_recv().expect("buffered"), launch(&["one"]));
    assert_eq!(received.try_recv().expect("buffered"), launch(&["two"]));
}

#[test]
fn a_stale_socket_file_is_taken_over() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    // A socket file nobody listens on, as a killed process leaves it.
    drop(UnixListener::bind(&endpoint).expect("binds"));
    assert!(endpoint.exists());

    let fresh = instance(&endpoint);
    assert_eq!(fresh.acquire().expect("takes over"), InstanceRole::Primary);
    let second = instance(&endpoint);
    assert_eq!(
        second.acquire().expect("sees the new primary"),
        InstanceRole::Secondary
    );
}

#[test]
fn a_predecessor_that_never_answers_is_taken_over_after_the_retry_window() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    // The fake predecessor listens and accepts nothing, like a
    // wedged process.
    let predecessor = UnixListener::bind(&endpoint).expect("binds");

    let started = Instant::now();
    let fresh = instance(&endpoint);
    assert_eq!(fresh.acquire().expect("takes over"), InstanceRole::Primary);
    assert!(started.elapsed() >= quick().retry_window);
    drop(predecessor);
}

#[test]
fn a_predecessor_that_answers_late_is_waited_for() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let predecessor = UnixListener::bind(&endpoint).expect("binds");
    // Answers the second ping only: the first one times out while the
    // predecessor is "busy".
    let answerer = thread::spawn(move || {
        let (first, _) = predecessor.accept().expect("first ping");
        let (mut second, _) = predecessor.accept().expect("second ping");
        drop(first);
        read_line(&second).expect("reads the ping");
        second.write_all(b"ok\n").expect("answers");
    });

    let second = instance(&endpoint);
    assert_eq!(second.acquire().expect("waits"), InstanceRole::Secondary);
    answerer.join().expect("answerer finishes");
}

#[test]
fn a_bind_failure_is_an_error_not_a_second_instance() {
    let dir = private_tmp();
    // Longer than `sun_path`, so `bind` refuses it.
    let endpoint = dir.path().join("s".repeat(120));
    let error = instance(&endpoint).acquire().expect_err("cannot bind");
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
    assert!(
        find_source::<io::Error>(&error).is_some(),
        "the OS error is a source: {}",
        chain(&error)
    );
    assert!(
        chain(&error).contains("bind"),
        "the step is named: {}",
        chain(&error)
    );
}

#[test]
fn a_directory_that_cannot_be_created_keeps_the_os_error_as_its_source() {
    let dir = private_tmp();
    let file = dir.path().join("a-file");
    fs::write(&file, "not a directory").expect("writes");

    let error = prepare_socket_dir(&shared(&file.join("below").join("control.sock")))
        .expect_err("a file cannot hold a directory");

    assert!(
        find_source::<io::Error>(&error).is_some(),
        "{}",
        chain(&error)
    );
    assert!(chain(&error).contains("create"), "{}", chain(&error));
}

#[test]
fn a_lock_file_that_cannot_be_created_keeps_the_os_error_as_its_source() {
    let dir = private_tmp();
    // A directory sits where the lock file belongs, so creating the
    // file fails after the endpoint's directory is fine.
    fs::create_dir(dir.path().join("si.lock")).expect("creates");

    let error = instance(&dir.path().join("si.sock"))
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
    let dir = private_tmp();
    let started = Instant::now();
    let error = instance(&dir.path().join("none.sock"))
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
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let listener = UnixListener::bind(&endpoint).expect("binds");
    let primary = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accepts");
        read_line(&stream).expect("reads the request");
        (&stream).write_all(b"huh\n").expect("answers");
    });

    let error = instance(&endpoint)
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
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    assert!(endpoint.exists());
    drop(primary);
    assert!(!endpoint.exists());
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
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    let successor = take_over(&endpoint);
    let id = file_id(&endpoint);

    primary.release().expect("releases");

    assert_untouched(&endpoint, &successor, id);
}

#[test]
fn dropping_a_primary_leaves_the_endpoint_of_a_successor_that_took_the_path_over() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    let successor = take_over(&endpoint);
    let id = file_id(&endpoint);

    drop(primary);

    assert_untouched(&endpoint, &successor, id);
}

#[test]
fn the_endpoint_is_private_to_the_user() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    let mode = fs::metadata(&endpoint).expect("exists").mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn a_tmp_directory_another_user_could_enter_is_refused() {
    let dir = private_tmp();
    let open = dir.path().join("open");
    fs::create_dir(&open).expect("creates");
    fs::set_permissions(&open, Permissions::from_mode(0o755)).expect("chmod");
    // The tempdir lives under /tmp, so the check applies.
    let error = prepare_dir(&shared(&open.join("si.sock")), uid()).expect_err("refused");
    assert!(
        format!("{error:#}").contains("not a private directory"),
        "{error:#}"
    );
}

#[test]
fn a_symlink_to_a_private_directory_is_refused() {
    let dir = private_tmp();
    let target = dir.path().join("target");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&target)
        .expect("creates");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&target, &link).expect("links");

    let error = prepare_dir(&shared(&link.join("si.sock")), uid()).expect_err("refused");

    assert!(format!("{error:#}").contains("symbolic link"), "{error:#}");
}

#[test]
fn a_removed_short_directory_with_a_missing_parent_is_recreated_private() {
    let dir = private_tmp();
    let endpoint = dir.path().join("outer").join("inner").join("si.sock");

    prepare_dir(&shared(&endpoint), uid()).expect("creates the chain");

    for created in [dir.path().join("outer"), dir.path().join("outer/inner")] {
        let mode = fs::metadata(&created).expect("exists").mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", created.display());
    }
}

#[test]
fn a_directory_of_the_user_temp_kind_is_checked_wherever_it_lies() {
    let anywhere = tempfile::tempdir().expect("temp dir");
    let open = anywhere.path().join("open");
    fs::create_dir(&open).expect("creates");
    fs::set_permissions(&open, Permissions::from_mode(0o755)).expect("chmod");
    let location = SocketLocation {
        path: open.join("si.sock"),
        home: SocketHome::UserTemp,
    };

    let error = prepare_dir(&location, uid()).expect_err("refused");

    assert!(
        format!("{error:#}").contains("not a private directory"),
        "{error:#}"
    );
}

#[test]
fn a_data_directory_is_not_held_to_the_private_rules() {
    let dir = private_tmp();
    let target = dir.path().join("volume");
    fs::create_dir(&target).expect("creates");
    fs::set_permissions(&target, Permissions::from_mode(0o755)).expect("chmod");
    let link = dir.path().join("app.torchsnap");
    std::os::unix::fs::symlink(&target, &link).expect("links");
    let location = SocketLocation {
        path: link.join("si.sock"),
        home: SocketHome::DataDir,
    };

    prepare_dir(&location, uid()).expect("a linked, open data directory is the user's own");
}

#[test]
fn a_temp_directory_nobody_else_can_replace_is_trusted() {
    let dir = private_tmp();
    let euid = uid();
    let open = dir.path().join("open");
    fs::create_dir(&open).expect("creates");
    fs::set_permissions(&open, Permissions::from_mode(0o755)).expect("chmod");

    assert_eq!(
        trusted_temp_dir(dir.path(), euid),
        Some(dir.path().to_path_buf())
    );
    assert_eq!(trusted_temp_dir(&open, euid), Some(open.clone()));
}

#[test]
fn a_temp_directory_that_others_can_write_a_link_or_a_stranger_is_not_trusted() {
    let dir = private_tmp();
    let euid = uid();
    let writable = dir.path().join("writable");
    fs::create_dir(&writable).expect("creates");
    fs::set_permissions(&writable, Permissions::from_mode(0o777)).expect("chmod");
    let group_writable = dir.path().join("group");
    fs::create_dir(&group_writable).expect("creates");
    fs::set_permissions(&group_writable, Permissions::from_mode(0o770)).expect("chmod");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(dir.path(), &link).expect("links");
    let file = dir.path().join("file");
    fs::write(&file, b"").expect("writes");

    for (what, path, owner) in [
        ("world writable", writable.as_path(), euid),
        ("group writable", group_writable.as_path(), euid),
        ("symbolic link", link.as_path(), euid),
        ("regular file", file.as_path(), euid),
        ("missing", &dir.path().join("missing"), euid),
        ("another user's", dir.path(), euid.wrapping_add(1)),
    ] {
        assert_eq!(trusted_temp_dir(path, owner), None, "{what}");
    }
}

#[test]
fn a_regular_file_at_the_directory_name_is_refused() {
    let dir = private_tmp();
    let file = dir.path().join("ts-file");
    fs::write(&file, b"").expect("writes");
    fs::set_permissions(&file, Permissions::from_mode(0o600)).expect("chmod");

    let error = check_private_dir(&file, uid()).expect_err("refused");

    assert!(
        format!("{error:#}").contains("not a directory"),
        "{error:#}"
    );
}

#[test]
fn a_directory_of_another_user_is_refused() {
    let dir = private_tmp();

    let error = check_private_dir(dir.path(), uid().wrapping_add(1)).expect_err("refused");

    assert!(
        format!("{error:#}").contains("not a private directory"),
        "{error:#}"
    );
}

#[test]
fn a_socket_directory_that_is_gone_is_made_private_again() {
    let dir = private_tmp();
    let socket = dir.path().join("short").join("control.sock");

    prepare_socket_dir(&shared(&socket)).expect("creates the directory");

    let mode = fs::metadata(socket.parent().expect("has a parent"))
        .expect("exists")
        .mode()
        & 0o777;
    assert_eq!(mode, 0o700);
}

#[test]
fn the_shared_tmp_fallback_is_logged_as_a_warning() {
    let tmp = SocketLocation {
        path: PathBuf::from("/tmp/torchsnap-501-0123abcd/control.sock"),
        home: SocketHome::SharedTmp,
    };

    let records = capture(|| warn_if_shared_tmp(&tmp));

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Warn);
    assert!(records[0].message.contains("/tmp/torchsnap-501-0123abcd"));
}

#[test]
fn a_user_temp_or_data_directory_logs_nothing() {
    for home in [SocketHome::UserTemp, SocketHome::DataDir] {
        let location = SocketLocation {
            path: PathBuf::from("/somewhere/control.sock"),
            home,
        };

        let records = capture(|| warn_if_shared_tmp(&location));

        assert!(records.is_empty(), "{home:?} {records:?}");
    }
}

// ---------- peer check ----------

fn euid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

#[test]
fn a_primary_of_another_user_gets_no_request() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let listener = UnixListener::bind(&endpoint).expect("binds");

    let error = exchange(
        &endpoint,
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
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    let (sink, received) = mpsc::channel();
    primary.attach(Arc::new(move |launch| {
        sink.send(launch).expect("the test listens");
    }));
    let mut second = instance(&endpoint);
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
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    let mut second = instance(&endpoint);
    second.owner = euid().wrapping_add(1);

    // The probe cannot talk to a socket of another user, so it counts
    // as silent and the retry window ends in a takeover.
    let role = second.acquire().expect("acquires after the window");

    assert!(matches!(role, InstanceRole::Primary));
}

#[test]
fn a_primary_of_the_same_user_is_served() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");

    let reply = exchange(
        &endpoint,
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
    let dir = private_tmp();
    let endpoint = dir.path().join("peer.sock");
    let listener = UnixListener::bind(&endpoint).expect("binds");
    let _client = UnixStream::connect(&endpoint).expect("connects");
    let (server_side, _) = listener.accept().expect("accepts");

    assert_eq!(peer_uid(&server_side).expect("credentials"), euid());
}

// The test process cannot connect as another user, so the primary is
// told to serve a uid that is not the test's.
#[test]
fn a_connection_from_another_user_is_closed_without_reading_a_request() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let mut primary = instance(&endpoint);
    primary.owner = euid().wrapping_add(1);
    primary.acquire().expect("primary acquires");
    let received = collecting(&primary);

    instance(&endpoint)
        .forward(&launch(&["refused"]))
        .expect_err("the primary does not answer");

    assert!(received.try_recv().is_err(), "a launch was delivered");
}

#[test]
fn garbage_on_the_socket_does_not_stop_the_primary() {
    let dir = private_tmp();
    let endpoint = dir.path().join("si.sock");
    let primary = instance(&endpoint);
    primary.acquire().expect("acquires");
    let received = collecting(&primary);

    let mut stream = UnixStream::connect(&endpoint).expect("connects");
    stream.write_all(b"not json\n").expect("writes");
    drop(stream);
    instance(&endpoint)
        .forward(&launch(&["still-works"]))
        .expect("forwards");

    assert_eq!(next(&received), launch(&["still-works"]));
}
