// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Per-spawn directories
//
// Every spawn gets a fresh, empty directory tree that nothing
// else has written to. A program run without a rule `cwd` works
// in its `cwd/`, so no file the gadget planted earlier can act as
// its configuration. The tree is removed when the run ends.
//
// The tree lives in the profile's spawn base: the per-user `$TMPDIR`
// below `/var/folders/` on macOS, the run directory of the app on
// Linux. Both are directories no other user can write. The 0700 mode
// and the chmod-then-remove cleanup rely on Unix permissions.
// =========================================================

use std::path::PathBuf;

use torchsnap_base::console::{Collector, Log};

const SPAWN_DIR_PREFIX: &str = "torchsnap-command-";

/// Spawn directories older than this are left over from a host that
/// exited without removing them; it is longer than any command may run.
pub(super) const STALE_SPAWN_DIR_TTL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Remove spawn directories in `base` that a crashed or killed host
/// left behind: entries with the spawn prefix that are directories
/// (not symlinks), owned by this user, and older than `max_age`.
/// Best effort; an entry that cannot be inspected or removed stays.
pub(super) fn sweep_stale_spawn_dirs(base: &std::path::Path, max_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(SPAWN_DIR_PREFIX)
        {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        #[cfg(unix)]
        let owned_by_us = {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: `getuid` has no preconditions and cannot fail.
            meta.uid() == unsafe { libc::getuid() }
        };
        #[cfg(not(unix))]
        let owned_by_us = true;
        let stale = meta
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > max_age);
        if meta.is_dir() && owned_by_us && stale {
            make_tree_removable(&path);
            torchsnap_base::best_effort::remove_dir_all(&path);
        }
    }
}

/// The directories of one spawn, removed on drop: the working
/// directory for a rule without `cwd`, and the child's `HOME` and
/// `TMPDIR`, kept apart so the program's temporary files do not
/// land where it looks for configuration.
pub(super) struct SpawnDirs {
    root: PathBuf,
    cwd: PathBuf,
    home: PathBuf,
    tmp: PathBuf,
    /// Where the failure to remove the tree is reported.
    console: Log,
}

impl SpawnDirs {
    pub(super) fn create(base: &std::path::Path) -> std::io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(SPAWN_DIR_PREFIX);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        // Until `keep`, a failure below removes the half-built tree.
        let root = builder.tempdir_in(base)?;
        let [cwd, home, tmp] = ["cwd", "home", "tmp"].map(|name| root.path().join(name));
        for dir in [&cwd, &home, &tmp] {
            private_dir_builder().create(dir)?;
        }
        Ok(Self {
            root: root.keep(),
            cwd,
            home,
            tmp,
            console: Collector::new(false).log(),
        })
    }

    pub(super) fn with_console(mut self, console: Log) -> Self {
        self.console = console;
        self
    }

    pub(super) fn cwd(&self) -> &std::path::Path {
        &self.cwd
    }

    pub(super) fn home(&self) -> &std::path::Path {
        &self.home
    }

    pub(super) fn tmp(&self) -> &std::path::Path {
        &self.tmp
    }
}

impl Drop for SpawnDirs {
    fn drop(&mut self) {
        // A program may leave directories it made read-only, which
        // `remove_dir_all` cannot empty.
        make_tree_removable(&self.root);
        if let Err(e) = std::fs::remove_dir_all(&self.root) {
            torchsnap_base::record!(
                self.console,
                Warn,
                "gadget.cap.command",
                path = self.root, reason = e.to_string();
                "Could not remove the spawn directory \"{}\": {e}",
                self.root.display()
            );
        }
    }
}

fn private_dir_builder() -> std::fs::DirBuilder {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new()
    }
}

/// Give the owner full access to every directory below `root`,
/// without following symlinks, so the whole tree can be removed.
fn make_tree_removable(root: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        // Iterative, since a program can nest directories deeper than
        // the stack would allow for recursion.
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(meta) = std::fs::symlink_metadata(&dir) else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let mode = meta.permissions().mode();
            if mode & 0o700 != 0o700 {
                torchsnap_base::best_effort::discard(
                    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode | 0o700)),
                    "a directory that cannot be made writable fails the removal that follows",
                );
            }
            if let Ok(entries) = std::fs::read_dir(&dir) {
                pending.extend(entries.flatten().map(|entry| entry.path()));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = root;
}

#[cfg(test)]
#[path = "spawn_dirs_tests.rs"]
mod tests;
