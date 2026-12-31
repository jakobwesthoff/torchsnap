// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compile-cache directories that tests of gadget bridges share.
//!
//! A bridge compiles its gadget's WASM on first use and writes the compiled
//! file to its cache directory. Tests give every bridge a directory of its
//! own and would compile and write the same fixture again each time. Here a
//! directory belongs to one WASM content and lives in the directory of the
//! build's profile, so every test of every test executable that uses the
//! content reads one compiled file.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The cache directory of the WASM `content`, with `warm` run once per
/// process before the first caller gets the path.
///
/// One directory holds one content because a cache removes every other
/// compiled file in its directory when it is used. `warm` is the place to
/// compile `content` into the directory: it runs under the key's lock, so
/// two tests never compile the same content at once, and a compile problem
/// (or a repair of a file an earlier run left) happens there and not inside
/// a test that looks at the bridge's console. nextest runs each test in a
/// process of its own, so the lock is a file, which the system releases
/// when a process dies.
///
/// The directory is `test-compile-cache/<hash of content>` in the profile's
/// directory of the build, such as `target/debug`.
pub fn dir_for(content: &[u8], warm: impl FnOnce(&Path)) -> PathBuf {
    static WARMED: Mutex<Option<HashMap<String, Arc<Mutex<bool>>>>> = Mutex::new(None);

    let key = blake3::hash(content).to_hex().to_string();
    let dir = cache_root().join(&key);

    let entry = WARMED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .entry(key)
        .or_default()
        .clone();
    let mut warmed = entry.lock().unwrap_or_else(PoisonError::into_inner);
    if !*warmed {
        std::fs::create_dir_all(&dir).expect("the compile cache directory is created");
        let lock = File::create(dir.join(LOCK_FILE)).expect("the lock file is created");
        lock.lock().expect("the lock is taken");
        warm(&dir);
        *warmed = true;
    }
    dir
}

/// The file in a content's directory whose lock a process holds while it
/// warms the directory.
const LOCK_FILE: &str = "lock";

fn cache_root() -> PathBuf {
    let executable = std::env::current_exe().expect("the test executable has a path");
    profile_directory(&executable)
        .expect("cargo builds a test executable below `deps` or `build`")
        .join("test-compile-cache")
}

/// The directory of the profile `executable` was built in. Cargo puts a test
/// executable into `<profile>/deps/` or, with the newer layout, into
/// `<profile>/build/<package>/<hash>/out/`, whose hash is another one for
/// each executable.
fn profile_directory(executable: &Path) -> Option<&Path> {
    executable
        .ancestors()
        .find(|directory| {
            directory
                .file_name()
                .is_some_and(|name| name == "deps" || name == "build")
        })
        .and_then(Path::parent)
}

#[cfg(test)]
#[path = "compile_cache_tests.rs"]
mod tests;
