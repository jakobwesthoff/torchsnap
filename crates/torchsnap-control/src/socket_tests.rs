// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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

    let (listener, _) = bind_restricted(&path, restrict_to_owner).expect("socket opens");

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

    let (_listener, _) = bind_restricted(&path, |private| {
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
async fn a_failed_link_removes_the_socket_and_its_private_dir() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    std::fs::create_dir(&path).expect("directory in the socket's place");
    std::fs::write(path.join("keep"), "kept").expect("file in that directory");

    bind_restricted(&path, restrict_to_owner).expect_err("link onto a directory fails");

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

    let (_listener, _) = bind_restricted(&path, restrict_to_owner).expect("socket opens");

    assert_eq!(entries(dir.path()), vec!["control.sock"]);
}

/// A pid no process has: above every kernel's pid limit, yet a valid `pid_t`.
const NO_SUCH_PID: u32 = i32::MAX as u32;

fn leftover(dir: &Path, pid: u32) -> PathBuf {
    let leftover = dir.join(format!(".control-{pid}.tmp"));
    std::fs::create_dir(&leftover).expect("leftover dir");
    std::fs::write(leftover.join("control.sock"), "").expect("leftover file");
    leftover
}

#[test]
fn the_sweep_removes_leftovers_of_pids_that_do_not_run() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    leftover(dir.path(), NO_SUCH_PID);

    sweep_stale_private_dirs(&path, own_uid(), process_runs);

    assert_eq!(entries(dir.path()), Vec::<String>::new());
}

#[test]
fn the_sweep_keeps_leftovers_of_running_pids_and_our_own() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    // SAFETY: getppid has no preconditions.
    let parent = u32::try_from(unsafe { libc::getppid() }).expect("positive pid");
    leftover(dir.path(), parent);
    leftover(dir.path(), std::process::id());

    // Our own pid never counts as stale, whatever `runs` says.
    sweep_stale_private_dirs(&path, own_uid(), |pid| pid == parent);

    assert_eq!(entries(dir.path()).len(), 2);
    assert!(process_runs(parent));
    assert!(process_runs(std::process::id()));
    assert!(!process_runs(NO_SUCH_PID));
}

#[test]
fn the_sweep_keeps_leftovers_of_another_owner() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    leftover(dir.path(), NO_SUCH_PID);

    sweep_stale_private_dirs(&path, own_uid().wrapping_add(1), process_runs);

    assert_eq!(
        entries(dir.path()),
        vec![format!(".control-{NO_SUCH_PID}.tmp")]
    );
}

#[test]
fn the_sweep_touches_only_directories_named_like_a_leftover() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    let outside = tempfile::tempdir().expect("outside dir");
    std::fs::write(outside.path().join("precious"), "kept").expect("file");
    let names = [
        ".control-abc.tmp",
        ".control-.tmp",
        ".control--5.tmp",
        ".control-99999999999.tmp",
        ".control-123.tmpx",
        "control-123.tmp",
        "other",
    ];
    for name in names {
        std::fs::create_dir(dir.path().join(name)).expect("bystander dir");
    }
    std::fs::write(
        dir.path().join(format!(".control-{NO_SUCH_PID}.tmp")),
        "file",
    )
    .expect("a file named like a leftover");
    let link = dir.path().join(format!(".control-{}.tmp", NO_SUCH_PID - 1));
    std::os::unix::fs::symlink(outside.path(), &link).expect("symlink");
    std::fs::write(&path, "socket stand-in").expect("socket path");

    sweep_stale_private_dirs(&path, own_uid(), |_| false);

    assert_eq!(entries(dir.path()).len(), names.len() + 3);
    assert!(
        std::fs::symlink_metadata(&link)
            .expect("link stays")
            .is_symlink()
    );
    assert_eq!(
        std::fs::read_to_string(outside.path().join("precious")).expect("target intact"),
        "kept"
    );
}

#[test]
fn the_sweep_tolerates_a_missing_data_dir() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("missing").join("control.sock");

    sweep_stale_private_dirs(&path, own_uid(), |_| false);

    assert_eq!(entries(dir.path()), Vec::<String>::new());
}

#[tokio::test]
async fn starting_the_server_sweeps_leftovers_of_dead_pids() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    leftover(dir.path(), NO_SUCH_PID);

    let (listener, _id) = bind_over(&path).expect("socket opens");

    assert_eq!(entries(dir.path()), vec!["control.sock"]);
    drop(listener);
}

#[tokio::test]
async fn a_missing_data_dir_fails_without_creating_anything() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("missing").join("control.sock");

    let error = bind_restricted(&path, restrict_to_owner).expect_err("no data dir");

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert_eq!(entries(dir.path()), Vec::<String>::new());
}
