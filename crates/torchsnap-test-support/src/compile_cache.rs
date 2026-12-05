// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compile-cache directories that tests of gadget bridges share.
//!
//! A bridge compiles its gadget's WASM on first use and writes the compiled
//! file to its cache directory. Tests give every bridge a directory of its
//! own and would compile and write the same fixture again each time. Here a
//! directory belongs to one WASM content and lives under the target
//! directory, so every test of every test process that uses the content
//! reads one compiled file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The cache directory of the WASM `content`, with `warm` run once per
/// process before the first caller gets the path.
///
/// One directory holds one content because a cache removes every other
/// compiled file in its directory when it is used. `warm` is the place to
/// compile `content` into the directory: it runs under the key's lock, so
/// two tests of this process never write the same file at once, and a
/// compile problem (or a repair of a file an earlier run left) happens there
/// and not inside a test that looks at the bridge's console.
///
/// The directory is `test-compile-cache/<hash of content>` next to the
/// `deps` directory the running test executable lives in, so it follows the
/// target directory and the profile of the build.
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
        warm(&dir);
        *warmed = true;
    }
    dir
}

fn cache_root() -> PathBuf {
    let exe = std::env::current_exe().expect("the test executable has a path");
    exe.parent()
        .and_then(Path::parent)
        .expect("a test executable lives in <target>/<profile>/deps")
        .join("test-compile-cache")
}
