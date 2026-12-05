// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn only_the_dataless_flag_marks_a_file_dataless() {
    assert!(is_dataless(SF_DATALESS));
    // `UF_HIDDEN` beside it.
    assert!(is_dataless(SF_DATALESS | 0x8000));
    assert!(!is_dataless(0));
    assert!(!is_dataless(0x8000));
    // `SF_ARCHIVED`, a neighbour in the super-user half.
    assert!(!is_dataless(0x0001_0000));
}

#[test]
fn a_file_with_its_content_reads_when_dataless_files_are_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp.path().join("notes.txt");
    std::fs::write(&file, b"milk").expect("write");
    let canonical = file.canonicalize().expect("canonical");

    assert_eq!(
        read_regular_file(&canonical, 100, true).expect("reads"),
        b"milk"
    );
    assert_eq!(
        read_regular_file(&canonical, 100, false).expect("reads"),
        b"milk"
    );
}

#[test]
fn the_initial_capacity_never_trusts_a_declared_size_past_the_cap() {
    const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

    assert_eq!(initial_capacity(5, 100), 5);
    assert_eq!(initial_capacity(100, 100), 100);
    // One byte of room for the sentinel, so reading small files never grows the buffer.
    assert_eq!(initial_capacity(101, 100), 101);
    assert_eq!(initial_capacity(102, 100), 101);
    assert_eq!(initial_capacity(u64::MAX, 100), 101);
    // A large honest or lying claim is reserved only up to the bound.
    let bound = MAX_INITIAL_RESERVATION_BYTES as usize;
    assert_eq!(initial_capacity(1 << 62, MAX_ASSET_BYTES), bound);
    assert_eq!(initial_capacity(2 * bound as u64, MAX_ASSET_BYTES), bound);
    assert_eq!(
        initial_capacity(bound as u64 - 1, MAX_ASSET_BYTES),
        bound - 1
    );
    // A cap of `u64::MAX` must not overflow the sentinel byte.
    assert_eq!(initial_capacity(7, u64::MAX), 7);
}

/// A directory the caller resolved is swapped for a symlink to another
/// directory before the open. `O_NOFOLLOW` guards only the last
/// component, so the open follows the link, and only the handle's own
/// path shows it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_directory_swapped_for_a_symlink_after_resolution_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().canonicalize().expect("canonical root");
    let allowed = root.join("allowed");
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir(&allowed).expect("allowed dir");
    std::fs::create_dir(&elsewhere).expect("other dir");
    std::fs::write(allowed.join("note.txt"), "allowed").expect("allowed file");
    std::fs::write(elsewhere.join("note.txt"), "elsewhere").expect("other file");
    let resolved = allowed.join("note.txt").canonicalize().expect("resolves");

    std::fs::rename(&allowed, root.join("moved")).expect("move the directory away");
    std::os::unix::fs::symlink(&elsewhere, &allowed).expect("swap in the link");
    let result = open_regular_file(&resolved);

    let error = result.expect_err("the link leads to another directory");
    assert!(
        matches!(&error, FileReadError::Io(e) if e.raw_os_error() == Some(libc::ELOOP)),
        "{error:?}"
    );
}

/// A path that spells a file's name in another case opens the same file
/// on a case-insensitive volume. The kernel reports the spelling it
/// has cached, so a comparison of paths would refuse the read.
#[cfg(unix)]
#[test]
fn a_path_in_another_case_opens_on_a_case_insensitive_volume() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().canonicalize().expect("canonical root");
    std::fs::write(root.join("Note.txt"), "fine").expect("file");
    // On a case-sensitive volume the other spelling is another file and
    // there is nothing to test; the source may not print a skip notice.
    if !root.join("NOTE.TXT").exists() {
        return;
    }

    let (_, length) =
        open_regular_file(&root.join("NOTE.TXT")).expect("the same file under another spelling");

    assert_eq!(length, 4);
}

#[cfg(unix)]
#[test]
fn a_file_at_its_resolved_path_opens() {
    let root = tempfile::tempdir().expect("tempdir");
    let file = root.path().join("note.txt");
    std::fs::write(&file, "fine").expect("file");
    let resolved = file.canonicalize().expect("resolves");

    let (_, length) = open_regular_file(&resolved).expect("nothing moved");

    assert_eq!(length, 4);
}

#[test]
fn a_read_of_exactly_the_cap_succeeds_and_one_more_byte_is_refused() {
    let at_cap = read_capped(&mut [7u8; 10].as_slice(), 10, 10).expect("at the cap");
    assert_eq!(at_cap.len(), 10);

    let error = read_capped(&mut [7u8; 11].as_slice(), 10, 11).expect_err("over the cap");
    assert!(
        matches!(error, FileReadError::TooLarge { limit: 10 }),
        "{error:?}"
    );
}
