// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot export as tests open it: the directory of the checkout, and
//! the pack `tools/build-mascot-pack` makes from it, so a test over the
//! pack runs the real builder and the real reader.

use std::fs::File;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use torchsnap_platform::MascotStore;

/// `assets/mascot/` of the checkout.
pub fn export_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/mascot")
}

/// The export as a pack, beside the test binary.
///
/// nextest starts a process per test, so the pack stays on disk for the
/// next one. A temporary directory held in a static would instead outlive
/// every process, as a static is never dropped.
pub fn pack_path() -> &'static Path {
    static PACK: OnceLock<PathBuf> = OnceLock::new();
    PACK.get_or_init(|| {
        let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/build-mascot-pack");
        let binary = std::env::current_exe().expect("a test knows its binary");
        cached_pack(&tool, &export_dir(), &binary)
    })
}

/// Puts the pack of [`pack_path`] into `directory` under the name a bundle
/// gives it. A link, as a copy would write the whole pack for every test.
pub fn link_pack_into(directory: &Path) {
    std::os::unix::fs::symlink(pack_path(), directory.join("mascots.pack")).expect("link the pack");
}

/// The pack `tool` makes from `source`, beside `binary`. Its name carries a
/// hash of the tool and of every file of the export, so a pack that exists
/// is the one these inputs give, and it is built only when there is none.
fn cached_pack(tool: &Path, source: &Path, binary: &Path) -> PathBuf {
    let mut prefix = binary
        .file_name()
        .expect("a binary has a file name")
        .to_str()
        .expect("cargo names binaries in ASCII")
        .to_owned();
    prefix.push_str(".mascots");
    let pack = binary.with_file_name(format!("{prefix}-{:016x}.pack", key_of(tool, source)));
    // The builder renames a finished file into place, so a pack that exists
    // is whole.
    if pack.is_file() {
        return pack;
    }

    // Test processes that start together would each build the pack.
    let lock = File::create(binary.with_file_name(format!("{prefix}.lock")))
        .expect("the lock file beside the test binary opens");
    lock.lock().expect("the lock is taken");
    if !pack.is_file() {
        remove_packs(binary, &prefix);
        build(tool, source, &pack);
    }
    pack
}

fn key_of(tool: &Path, source: &Path) -> u64 {
    let mut files: Vec<PathBuf> = std::fs::read_dir(source)
        .expect("the export is a directory")
        .map(|entry| entry.expect("the export lists its files").path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();

    let mut hasher = DefaultHasher::new();
    std::fs::read(tool)
        .expect("the pack builder is readable")
        .hash(&mut hasher);
    for file in files {
        file.file_name().hash(&mut hasher);
        std::fs::read(&file)
            .expect("a file of the export is readable")
            .hash(&mut hasher);
    }
    hasher.finish()
}

/// Removes the packs that earlier inputs of this binary left.
fn remove_packs(binary: &Path, prefix: &str) {
    let directory = binary.parent().expect("a binary lies in a directory");
    for entry in std::fs::read_dir(directory).expect("the directory of the binary lists") {
        let path = entry.expect("the directory of the binary lists").path();
        let is_pack = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(prefix) && name.ends_with(".pack"));
        if is_pack {
            std::fs::remove_file(&path).expect("an outdated pack is removed");
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test builds the pack with the repository's tool and waits for it"
)]
fn build(tool: &Path, source: &Path, pack: &Path) {
    let status = Command::new("python3")
        .arg(tool)
        .arg(source)
        .arg(pack)
        .status()
        .expect("python3 runs the pack builder");
    assert!(status.success(), "tools/build-mascot-pack failed");
}

/// A store over the export's directory.
pub fn dir_store() -> Arc<MascotStore> {
    Arc::new(MascotStore::open(&export_dir()).expect("the checkout has the export"))
}

/// A store over the export's pack.
pub fn pack_store() -> Arc<MascotStore> {
    Arc::new(MascotStore::open(pack_path()).expect("the builder wrote a readable pack"))
}

#[cfg(test)]
#[path = "mascot_set_tests.rs"]
mod tests;
