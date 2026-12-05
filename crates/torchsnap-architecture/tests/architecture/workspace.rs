// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Walking the workspace: its crates and their Rust files.

use std::path::{Path, PathBuf};

pub(crate) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(crate) fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Build output and the standalone wasm fixture crates' targets.
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

pub(crate) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Whether `path` is the test file of a module, named `tests.rs` or
/// `<stem>_tests.rs`. Tests live in such sibling files, never inline.
pub(crate) fn is_test_file_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
}

pub(crate) fn crate_dir(name: &str) -> PathBuf {
    workspace_root().join("crates").join(name)
}

/// The crates under `crates/`: the app and the crates it is built from.
pub(crate) const CRATES: &[&str] = &[
    "torchsnap-core",
    "torchsnap-platform",
    "torchsnap-test-support",
    "torchsnap-updates",
    "torchsnap-control",
    "torchsnap-install",
    "torchsnap-base",
    "torchsnap-console",
    "torchsnap-storage",
    "torchsnap-settings",
    "torchsnap-host-api",
    "torchsnap-images",
    "torchsnap-network",
    "torchsnap-gadget-source",
    "torchsnap-caps",
    "torchsnap-gadget-runtime",
    "torchsnap-builtin-gadgets",
    "torchsnap-gadget-host",
    "torchsnap-markdown",
    "torchsnap-ui",
    "torchsnap-app",
    "torchsnap-architecture",
];

/// The crates the app is built from that live in the gadgets workspace and
/// keep the source rules all the same, by their directory below the
/// workspace root: the SQL rules of a gadget's connection, the rules of a
/// gadget's manifest and the link rule, which core links.
pub(crate) const GADGET_WORKSPACE_CRATES: &[&str] = &[
    "gadgets/gadget-sql",
    "gadgets/gadget-manifest",
    "gadgets/link",
];

/// The directories of the [`CRATES`] and the [`GADGET_WORKSPACE_CRATES`].
pub(crate) fn source_crate_dirs() -> Vec<PathBuf> {
    CRATES
        .iter()
        .map(|name| crate_dir(name))
        .chain(
            GADGET_WORKSPACE_CRATES
                .iter()
                .map(|dir| workspace_root().join(dir)),
        )
        .collect()
}

/// The Rust files of the [`source_crate_dirs`]: sources, tests, examples,
/// build scripts and the core fixture crates.
pub(crate) fn all_crate_files() -> Vec<PathBuf> {
    source_crate_dirs()
        .iter()
        .flat_map(|dir| rust_files(dir))
        .collect()
}
