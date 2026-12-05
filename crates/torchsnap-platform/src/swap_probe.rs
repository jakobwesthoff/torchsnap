// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What decides whether the atomic swap can replace the running app: the
//! user's right to change the app's folder and the bundle, and what the
//! swap's error number says when it is refused anyway. The module holds no
//! macOS call, so it compiles and runs where the `macos` module does not.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::PlatformError;

/// Whether the calling user may create and remove entries in `dir`.
/// Renaming a directory to another parent writes the directory itself, so
/// the swap needs this right on the app's folder and on the bundle.
fn may_change_dir(dir: &Path) -> io::Result<bool> {
    let path = CString::new(dir.as_os_str().as_bytes())?;
    // SAFETY: `path` is a valid NUL-terminated string that outlives the
    // call, and `access` only reads it.
    if unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EACCES | libc::EPERM | libc::EROFS) => Ok(false),
        _ => Err(error),
    }
}

/// Whether the calling user may change both the folder that holds `bundle`
/// and `bundle` itself, which the swap needs.
pub(crate) fn may_swap_in_place(bundle: &Path) -> io::Result<bool> {
    let parent = bundle.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} has no parent folder", bundle.display()),
        )
    })?;
    Ok(may_change_dir(parent)? && may_change_dir(bundle)?)
}

/// The error of a swap the OS refused. `ENOTSUP` is the answer of a file
/// system without `RENAME_SWAP`; a permission error is a folder the user
/// may not change. Both leave the installed app as it was, and the update
/// window offers the download for them. Any other error stays a failure.
pub(crate) fn swap_failure(operation: &'static str, error: io::Error) -> PlatformError {
    match error.raw_os_error() {
        Some(libc::ENOTSUP) => PlatformError::CannotSwap {
            operation,
            source: error.into(),
        },
        Some(libc::EACCES | libc::EPERM | libc::EROFS) => PlatformError::NotWritable {
            operation,
            source: error.into(),
        },
        _ => PlatformError::failed(operation, error),
    }
}

/// Whether a volume of file system type `name`, as `statfs` names it, can
/// exchange two paths in one step. Only APFS does among the file systems a
/// Mac boots from.
pub(crate) fn type_can_swap(name: &str) -> bool {
    name == "apfs"
}

#[cfg(test)]
#[path = "swap_probe_tests.rs"]
mod tests;
