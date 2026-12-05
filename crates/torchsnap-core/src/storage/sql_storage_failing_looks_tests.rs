// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

static FILES: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// SQLite names the file by its real path, which differs from the one a
/// test made where a directory is a link, as `/var` is on macOS.
fn real(file: &Path) -> PathBuf {
    std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())
}

pub(crate) fn fail_for(file: &Path) {
    FILES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(real(file));
}

pub(super) fn contains(file: &Path) -> bool {
    FILES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|files| files.contains(&real(file)))
}
