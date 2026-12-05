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
/// at its last component is a swap after resolution and is not followed.
pub(crate) fn open_regular_file(canonical: &Path) -> Result<(std::fs::File, u64), FileReadError> {
    let kind = std::fs::metadata(canonical)?;
    if !kind.is_file() {
        return Err(FileReadError::NotRegular);
    }

    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(canonical)?;
    let length = regular_length(&file)?;
    Ok((file, length))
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
/// than `cap` bytes. The file's length only sizes the buffer.
pub(crate) fn read_regular_file(canonical: &Path, cap: u64) -> Result<Vec<u8>, FileReadError> {
    let (mut file, declared) = open_regular_file(canonical)?;
    read_capped(&mut file, cap, declared)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_read_of_exactly_the_cap_succeeds_and_one_more_byte_is_refused() {
        let at_cap = read_capped(&mut [7u8; 10].as_slice(), 10, 10).expect("at the cap");
        assert_eq!(at_cap.len(), 10);

        let error = read_capped(&mut [7u8; 11].as_slice(), 10, 11).expect_err("over the cap");
        assert!(matches!(error, FileReadError::TooLarge(10)), "{error:?}");
    }
}
