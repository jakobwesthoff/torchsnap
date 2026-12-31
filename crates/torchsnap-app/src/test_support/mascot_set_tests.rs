// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use torchsnap_platform::MascotStore;

use super::{cached_pack, pack_path};

/// nextest runs every test in a process of its own, and a static is never
/// dropped, so a pack in a fresh temporary directory per process stays in
/// the system's temporary directory forever. Beside the test binary it is
/// one file per binary, which the next process uses again.
#[test]
fn the_pack_is_built_beside_the_test_binary() {
    let binary = std::env::current_exe().expect("a test knows its binary");
    let deps = binary.parent().expect("a binary lies in a directory");
    assert_eq!(pack_path().parent(), Some(deps));
    assert!(pack_path().is_file());
}

/// An export of one image and a copy of the real builder, both small and
/// the test's own to change.
struct Inputs {
    tmp: tempfile::TempDir,
}

impl Inputs {
    fn new() -> Self {
        let inputs = Self {
            tmp: tempfile::tempdir().expect("tempdir"),
        };
        std::fs::create_dir(inputs.source()).expect("create the export");
        for name in [
            "mascots.json",
            "mascot-groups.json",
            "timezone-coordinates.json",
        ] {
            std::fs::write(inputs.source().join(name), "{}").expect("write a data file");
        }
        inputs.set_image("one");
        let builder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/build-mascot-pack");
        std::fs::copy(builder, inputs.tool()).expect("copy the builder");
        inputs
    }

    fn source(&self) -> PathBuf {
        self.tmp.path().join("export")
    }

    fn tool(&self) -> PathBuf {
        self.tmp.path().join("build-mascot-pack")
    }

    fn set_image(&self, bytes: &str) {
        std::fs::write(self.source().join("snappy-x-96.webp"), bytes).expect("write the image");
    }

    fn pack(&self) -> PathBuf {
        cached_pack(&self.tool(), &self.source(), &self.tmp.path().join("tests"))
    }
}

#[test]
fn a_pack_of_unchanged_inputs_is_not_built_again() {
    let inputs = Inputs::new();
    let inode = |pack: &Path| std::fs::metadata(pack).expect("the pack exists").ino();

    let first = inputs.pack();
    let built = inode(&first);

    assert_eq!(inputs.pack(), first);
    assert_eq!(inode(&first), built, "the pack was built again");
}

/// A pack that stayed when its export changed would let every test over the
/// pack pass against an outdated one.
#[test]
fn a_changed_export_gives_a_new_pack_and_removes_the_old_one() {
    let inputs = Inputs::new();
    let first = inputs.pack();

    // Same length, so only the content tells the two apart.
    inputs.set_image("two");
    let second = inputs.pack();

    assert_ne!(second, first);
    let store = MascotStore::open(&second).expect("the builder wrote a readable pack");
    assert_eq!(&*store.read("snappy-x-96.webp").expect("the image"), b"two");
    assert!(!first.exists(), "the outdated pack stayed");
}

#[test]
fn a_changed_builder_gives_a_new_pack() {
    let inputs = Inputs::new();
    let first = inputs.pack();

    let mut code = std::fs::read_to_string(inputs.tool()).expect("read the builder");
    code.push_str("\n# changed\n");
    std::fs::write(inputs.tool(), code).expect("change the builder");

    assert_ne!(inputs.pack(), first);
}
