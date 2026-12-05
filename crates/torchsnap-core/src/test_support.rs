// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers the tests of this crate share.

use std::path::PathBuf;

/// Makes a directory read-only so files in it cannot be deleted, and
/// gives the permissions back when dropped so the temp dir can go.
pub(crate) struct ReadOnlyDir(PathBuf);

impl ReadOnlyDir {
    pub(crate) fn new(dir: PathBuf) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555))
            .expect("make the directory read-only");
        Self(dir)
    }
}

impl Drop for ReadOnlyDir {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755))
            .expect("the directory is still there to make writable again");
    }
}
