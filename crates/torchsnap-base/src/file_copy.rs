// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The copy of a file the user picked for a gadget
//
// A gadget's settings page lets the user pick a file, and the host keeps
// a copy of it in the gadget's data directory: the gadget may then read
// it under a static grant, and the original may move or change without
// the gadget noticing. The copy is written beside its place and renamed
// into it, so a copy that fails, or a process that stops halfway, leaves
// the old copy as it was.
// =========================================================

use std::io;
use std::path::Path;

/// Copies the regular file `from` to `to` and returns its length. `to` is
/// replaced in one rename, and what was there stays when the copy fails.
/// The directories above `to` are created.
pub fn copy_atomically(from: &Path, to: &Path) -> io::Result<u64> {
    let file_name = to
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the copy has no file name"))?;
    let dir = to
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the copy has no directory"))?;
    std::fs::create_dir_all(dir)?;

    // A name of its own beside `to`, so the rename stays on one filesystem
    // and a second pick never meets the first one's half-written file.
    let mut partial_name = std::ffi::OsString::from(".");
    partial_name.push(file_name);
    partial_name.push(format!(".{}.partial", std::process::id()));
    let partial = dir.join(partial_name);

    let copied = std::fs::copy(from, &partial).and_then(|length| {
        std::fs::rename(&partial, to)?;
        Ok(length)
    });
    if copied.is_err() {
        crate::best_effort::remove_file(&partial);
    }
    copied
}

/// Deletes the file at `path`. A file that is not there is deleted already.
pub fn remove_copy(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
#[path = "file_copy_tests.rs"]
mod tests;
