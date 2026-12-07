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

// ─── Reading a range of an open file ──────────────────────

fn ten_bytes() -> (tempfile::TempDir, std::fs::File) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("digits.txt");
    std::fs::write(&path, b"0123456789").expect("write");
    let file = std::fs::File::open(&path).expect("open");
    (dir, file)
}

#[test]
fn a_range_in_the_middle_of_a_file_reads_exactly_its_bytes() {
    let (_dir, file) = ten_bytes();

    assert_eq!(read_range(&file, 3, 4).expect("reads"), b"3456");
}

#[test]
fn a_range_that_reaches_past_the_end_is_cut_there() {
    let (_dir, file) = ten_bytes();

    assert_eq!(read_range(&file, 7, 100).expect("reads"), b"789");
}

#[test]
fn a_range_at_or_past_the_end_is_empty() {
    let (_dir, file) = ten_bytes();

    assert_eq!(read_range(&file, 10, 4).expect("reads"), b"");
    assert_eq!(read_range(&file, 11, 4).expect("reads"), b"");
    assert_eq!(read_range(&file, u64::MAX, 4).expect("reads"), b"");
}

#[test]
fn a_range_of_no_bytes_is_empty() {
    let (_dir, file) = ten_bytes();

    assert_eq!(read_range(&file, 2, 0).expect("reads"), b"");
}

#[test]
fn reads_in_any_order_do_not_disturb_each_other() {
    let (_dir, file) = ten_bytes();

    assert_eq!(read_range(&file, 8, 2).expect("reads"), b"89");
    assert_eq!(read_range(&file, 0, 2).expect("reads"), b"01");
    assert_eq!(read_range(&file, 8, 2).expect("reads"), b"89");
}

#[test]
fn a_range_does_not_reserve_what_the_file_cannot_give() {
    let (_dir, file) = ten_bytes();

    let bytes = read_range(&file, 0, u32::MAX as usize).expect("reads");

    assert_eq!(bytes, b"0123456789");
    assert!(bytes.capacity() < 1024 * 1024, "{}", bytes.capacity());
}

#[cfg(unix)]
#[test]
fn an_open_file_keeps_its_content_when_a_new_file_is_renamed_over_its_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("list.txt");
    std::fs::write(&path, b"old content").expect("write");
    let canonical = path.canonicalize().expect("canonical");
    let (file, length) = open_for_reading(&canonical, false).expect("opens");
    let replacement = dir.path().join("list.txt.new");
    std::fs::write(&replacement, b"new").expect("write");

    std::fs::rename(&replacement, &path).expect("rename over");

    assert_eq!(length, 11);
    assert_eq!(read_range(&file, 0, 100).expect("reads"), b"old content");
}

#[test]
fn opening_for_reading_refuses_what_is_no_regular_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let canonical = dir.path().canonicalize().expect("canonical");

    let error = open_for_reading(&canonical, false).expect_err("a directory is no file");

    assert!(matches!(error, FileReadError::NotRegular), "{error:?}");
}

#[test]
fn opening_for_reading_reports_a_missing_file_as_io_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let canonical = dir.path().canonicalize().expect("canonical");

    let error = open_for_reading(&canonical.join("gone.txt"), false).expect_err("no such file");

    assert!(
        matches!(&error, FileReadError::Io(e) if e.kind() == std::io::ErrorKind::NotFound),
        "{error:?}"
    );
}
