// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Deleting what the clipboard history built into the app left in a
//! profile. The clipboard gadget starts empty, so these files hold copies
//! that nothing shows any more.
//!
//! When this code can go is decided in
//! `01MAT297GWT5T01HP1REABYJ6A-decide-with-which-release-the-code-that-upgrades-old-profiles-goes.md`.

use std::io::ErrorKind;
use std::path::Path;

use torchsnap_gadget_manifest::GadgetId;

use super::paths::InstallPaths;

/// The clipboard gadget's id and the id it had before. Where both held
/// state at the rename, the old tree stayed (`renamed_gadgets`), and a
/// history in it would stay for good.
const GADGET_IDS: [&str; 2] = ["app-torchsnap-clipboard-manager", "clipboard-manager"];

/// The database of the built-in history below a state tree. The gadget's own
/// database is `sql/storage.sqlite3`, beside it.
const DATABASE_FILES: [&str; 3] = [
    "sql/clipboard.sqlite3",
    "sql/clipboard.sqlite3-wal",
    "sql/clipboard.sqlite3-shm",
];

/// The folder of the copies the built-in history kept as files: images
/// and contents too large for the database.
const CONTENT_FOLDER: &str = "files";

/// Deletes what the clipboard history built into releases up to
/// 0.19.0-beta.1 left in the gadget's state trees. Answers whether there was
/// anything. A file that cannot be deleted does not stop the rest: all are
/// tried, and the first failure is returned.
pub fn delete_native_clipboard_history(paths: &InstallPaths) -> anyhow::Result<bool> {
    let mut deleted = false;
    let mut failure = None;
    let mut note = |path: &Path, removed: std::io::Result<()>| match removed {
        Ok(()) => deleted = true,
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            let error = anyhow::Error::from(error).context(format!("remove {}", path.display()));
            failure.get_or_insert(error);
        }
    };
    for id in GADGET_IDS {
        let home = paths.home(&GadgetId::new(id).expect("a test deletes under both ids"));
        for file in DATABASE_FILES {
            let path = home.join(file);
            note(&path, std::fs::remove_file(&path));
        }
        let folder = home.join(CONTENT_FOLDER);
        note(&folder, std::fs::remove_dir_all(&folder));
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(deleted),
    }
}

#[cfg(test)]
#[path = "native_clipboard_history_tests.rs"]
mod tests;
