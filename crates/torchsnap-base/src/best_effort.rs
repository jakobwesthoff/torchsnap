// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Calls whose failure the caller has no use for. Each one says why, so
//! a result is never dropped without a reason in the code, and the
//! `let_underscore_must_use` lint (denied crate-wide) has exactly one
//! exception to account for.

use std::io;
use std::path::Path;

/// Drops `result`. `why` states what makes the failure harmless at this
/// call, such as a receiver that may be gone.
pub fn discard<T, E>(result: Result<T, E>, _why: &'static str) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "every caller states why its result is harmless"
    )]
    let _ = result;
}

/// Removes a file that is only a leftover. A file that is already gone
/// is the goal; any other failure is logged at debug level.
pub fn remove_file(path: &Path) {
    log_unless_missing("remove", path, std::fs::remove_file(path));
}

/// Removes a directory that is only a leftover, like [`remove_file`].
pub fn remove_dir_all(path: &Path) {
    log_unless_missing("remove", path, std::fs::remove_dir_all(path));
}

fn log_unless_missing(action: &str, path: &Path, result: io::Result<()>) {
    if let Err(error) = result
        && error.kind() != io::ErrorKind::NotFound
    {
        log::debug!(
            action = action, path:% = path.display(), reason:% = error;
            "Could not {action} {}: {error}", path.display()
        );
    }
}

#[cfg(test)]
#[path = "best_effort_tests.rs"]
mod tests;
