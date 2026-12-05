// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Bounded reads of regular files
//
// Reading a path that a gadget or an archive names must not
// hang the calling thread and must not fill memory. This module
// holds the pieces both readers share: opening a regular file
// without blocking, and reading a reader to its end under a cap.
// The callers decide how an error reads to their user, so the
// errors here carry no path.
// =========================================================

use std::io::Read;
use std::path::Path;

/// Why a bounded read failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FileReadError {
    /// The path is not a regular file: a directory, a FIFO, a device.
    #[error("not a regular file")]
    NotRegular,
    /// The content is longer than the cap.
    #[error("longer than the {0}-byte limit")]
    TooLarge(u64),
    /// The file is a placeholder of a file provider such as iCloud Drive,
    /// and reading it would wait for the download.
    #[error("not downloaded")]
    Dataless,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Most bytes reserved before a read starts. A larger file grows its
/// buffer while it is read.
pub(crate) const MAX_INITIAL_RESERVATION_BYTES: u64 = 1024 * 1024;

/// How many bytes to reserve before reading a file that declares
/// `declared` bytes under a limit of `cap`. The declared size is the
/// source's own claim, so it only ever lowers the reservation, and the
/// reservation stops at [`MAX_INITIAL_RESERVATION_BYTES`] and at one byte
/// past the cap, the room for the sentinel that shows a file is too long.
/// A claim of gigabytes over a few real bytes therefore does not leave a
/// buffer of that size behind.
pub(crate) fn initial_capacity(declared: u64, cap: u64) -> usize {
    let limit = cap.saturating_add(1).min(MAX_INITIAL_RESERVATION_BYTES);
    usize::try_from(declared.min(limit)).unwrap_or(usize::MAX)
}

/// Read `reader` to its end, refusing more than `cap` bytes. The read
/// stops one byte past the cap, so a deflate bomb never gets to fill
/// memory. `declared` is the size the source claims for the content, used
/// only to reserve the start of the buffer.
pub(crate) fn read_capped(
    reader: &mut (impl Read + ?Sized),
    cap: u64,
    declared: u64,
) -> Result<Vec<u8>, FileReadError> {
    let mut bytes = Vec::with_capacity(initial_capacity(declared, cap));
    reader.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > cap {
        return Err(FileReadError::TooLarge(cap));
    }
    Ok(bytes)
}

/// Open `canonical` for reading, which must be a regular file, and return
/// the handle with its length. Opening a FIFO for reading blocks until a
/// writer shows up, and opening it at all wakes a writer that waits in its
/// own open, so the type is checked before the open. The open itself is
/// non-blocking, and the handle's type is checked again, which covers a
/// file swapped for a FIFO in between. `canonical` holds no symlink, so one
/// anywhere in the path is a swap after resolution and is not followed.
pub(crate) fn open_regular_file(canonical: &Path) -> Result<(std::fs::File, u64), FileReadError> {
    open_checked(canonical, false)
}

/// [`open_regular_file`], refusing a dataless file before the open when
/// `refuse_dataless`, since opening one starts its download.
fn open_checked(
    canonical: &Path,
    refuse_dataless: bool,
) -> Result<(std::fs::File, u64), FileReadError> {
    let kind = std::fs::metadata(canonical)?;
    if !kind.is_file() {
        return Err(FileReadError::NotRegular);
    }
    if refuse_dataless && is_dataless_file(&kind) {
        return Err(FileReadError::Dataless);
    }

    let file = open_without_symlinks(canonical)?;
    let length = regular_length(&file)?;
    Ok((file, length))
}

/// Open `path` for reading without blocking and without following a
/// symlink in any component. Plain `O_NOFOLLOW` covers the last component
/// only, so a directory swapped for a symlink after the caller resolved
/// the path would be followed.
#[cfg(target_os = "macos")]
fn open_without_symlinks(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    // `O_NOFOLLOW_ANY` exists from macOS 11, the app's minimum.
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW_ANY)
        .open(path)
}

/// As on macOS, with `openat2` and `RESOLVE_NO_SYMLINKS` (Linux 5.6). A
/// kernel without it, or a sandbox that filters it, gets the last-component
/// check of `O_NOFOLLOW` alone.
#[cfg(target_os = "linux")]
fn open_without_symlinks(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::fd::FromRawFd as _;
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    // SAFETY: `open_how` is plain integers, for which all zeros is valid.
    // The struct is non-exhaustive, so it cannot be built field by field.
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = (libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) as u64;
    how.resolve = libc::RESOLVE_NO_SYMLINKS;
    // SAFETY: `openat2` reads the NUL-terminated path and the `open_how`
    // of the size given, both of which outlive the call.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            c_path.as_ptr(),
            &how,
            std::mem::size_of::<libc::open_how>(),
        )
    };
    if fd >= 0 {
        // SAFETY: the kernel returned this descriptor and nothing else owns it.
        return Ok(unsafe { std::fs::File::from_raw_fd(fd as i32) });
    }
    let error = std::io::Error::last_os_error();
    if !matches!(
        error.raw_os_error(),
        Some(libc::ENOSYS | libc::EPERM | libc::EINVAL)
    ) {
        return Err(error);
    }
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
}

/// Other Unix systems keep the last-component check of `O_NOFOLLOW`.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn open_without_symlinks(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
fn open_without_symlinks(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).open(path)
}

/// The length of the file behind `file`, which must be a regular file.
pub(crate) fn regular_length(file: &std::fs::File) -> Result<u64, FileReadError> {
    let opened = file.metadata()?;
    if !opened.is_file() {
        return Err(FileReadError::NotRegular);
    }
    Ok(opened.len())
}

/// Read the regular file at the canonical path `canonical`, refusing more
/// than `cap` bytes, and a dataless file when `refuse_dataless`. The
/// file's length only sizes the buffer.
pub(crate) fn read_regular_file(
    canonical: &Path,
    cap: u64,
    refuse_dataless: bool,
) -> Result<Vec<u8>, FileReadError> {
    let (mut file, declared) = open_checked(canonical, refuse_dataless)?;
    read_capped(&mut file, cap, declared)
}

/// `SF_DATALESS` of `<sys/stat.h>`: the file's content lives with a file
/// provider. The `libc` crate the workspace locks does not define it for
/// Apple targets.
#[cfg(any(target_os = "macos", test))]
const SF_DATALESS: u32 = 0x4000_0000;

/// Whether the `st_flags` of a file mark it dataless.
#[cfg(any(target_os = "macos", test))]
fn is_dataless(flags: u32) -> bool {
    flags & SF_DATALESS != 0
}

#[cfg(target_os = "macos")]
fn is_dataless_file(metadata: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;
    is_dataless(metadata.st_flags())
}

/// Other systems have no dataless files.
#[cfg(not(target_os = "macos"))]
fn is_dataless_file(_metadata: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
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
        const ASSET_CAP: u64 = 32 * 1024 * 1024;

        assert_eq!(initial_capacity(5, 100), 5);
        assert_eq!(initial_capacity(100, 100), 100);
        // One byte of room for the sentinel, so reading small files never grows the buffer.
        assert_eq!(initial_capacity(101, 100), 101);
        assert_eq!(initial_capacity(102, 100), 101);
        assert_eq!(initial_capacity(u64::MAX, 100), 101);
        // A large honest or lying claim is reserved only up to the bound.
        let bound = MAX_INITIAL_RESERVATION_BYTES as usize;
        assert_eq!(initial_capacity(1 << 62, ASSET_CAP), bound);
        assert_eq!(initial_capacity(2 * bound as u64, ASSET_CAP), bound);
        assert_eq!(initial_capacity(bound as u64 - 1, ASSET_CAP), bound - 1);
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

        let (_, length) = open_regular_file(&root.join("NOTE.TXT"))
            .expect("the same file under another spelling");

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
        assert!(matches!(error, FileReadError::TooLarge(10)), "{error:?}");
    }
}
