// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot export as tests open it: the directory of the checkout, and
//! the pack `tools/build-mascot-pack` makes from it, so a test over the
//! pack runs the real builder and the real reader.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use torchsnap_platform::MascotStore;

/// `assets/mascot/` of the checkout.
pub fn export_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/mascot")
}

/// The export as a pack, built once per test process beside the test
/// binary.
///
/// A static is never dropped, so a temporary directory held here would
/// outlive every process, and nextest starts one per test. Beside the
/// binary each binary keeps one pack, which the next process builds anew.
/// The builder writes a temporary file and renames it over the pack, so a
/// process that has the old pack open keeps reading the old file while
/// another one replaces it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test builds the pack with the repository's tool and waits for it"
)]
pub fn pack_path() -> &'static Path {
    static PACK: OnceLock<PathBuf> = OnceLock::new();
    PACK.get_or_init(|| {
        let binary = std::env::current_exe().expect("a test knows its binary");
        let mut name = binary
            .file_name()
            .expect("a binary has a file name")
            .to_os_string();
        name.push(".mascots.pack");
        let pack = binary.with_file_name(name);
        let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/build-mascot-pack");
        let status = Command::new("python3")
            .arg(tool)
            .arg(export_dir())
            .arg(&pack)
            .status()
            .expect("python3 runs the pack builder");
        assert!(status.success(), "tools/build-mascot-pack failed");
        pack
    })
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
