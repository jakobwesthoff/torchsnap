// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::fs::{FileTypeExt, PermissionsExt};

use super::*;

// The tests run under whatever umask the test runner has and never
// change it: the umask is process-wide and tests run in parallel.

/// The permission bits of `path`, in octal.
fn mode(path: &std::path::Path) -> String {
    let mode = std::fs::metadata(path)
        .expect("path exists")
        .permissions()
        .mode();
    format!("{:o}", mode & 0o777)
}

#[tokio::test]
async fn binds_a_0600_socket_directly_at_the_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");

    let (listener, id) = bind_over(&path).expect("socket opens");

    assert_eq!(mode(&path), "600");
    let file_type = std::fs::metadata(&path).expect("socket exists").file_type();
    assert!(file_type.is_socket());
    assert_eq!(SocketId::of(&path), Some(id));
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .expect("test dir is readable")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("control.sock")]);
    let _client = tokio::net::UnixStream::connect(&path)
        .await
        .expect("the owner connects");
    listener.accept().await.expect("the server accepts");
}

#[tokio::test]
async fn removes_a_leftover_file_before_it_binds() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("control.sock");
    std::fs::write(&path, "a leftover that is no socket").expect("leftover file");

    let (_listener, id) = bind_over(&path).expect("the leftover does not block the bind");

    assert_eq!(SocketId::of(&path), Some(id));
    assert!(
        std::fs::metadata(&path)
            .expect("socket exists")
            .file_type()
            .is_socket()
    );
}

#[tokio::test]
async fn a_missing_directory_fails_without_creating_anything() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("missing").join("control.sock");

    let error = bind_over(&path).expect_err("no directory to bind in");

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(!dir.path().join("missing").exists());
}
