// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn build_inputs_at_the_root_are_excluded() {
    for path in [
        "target",
        "target/debug/x",
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "src/lib.rs",
        ".gitignore",
        ".git",
        ".git/HEAD",
        ".cargo",
        ".cargo/config.toml",
    ] {
        assert!(is_excluded(path), "{path}");
    }
}

#[test]
fn the_same_names_deeper_down_are_content() {
    for path in [
        "assets/src/x.txt",
        "assets/target",
        "vendor/Cargo.toml",
        "docs/.gitignore",
        "sub/.git",
        "assets/.cargo/config.toml",
    ] {
        assert!(!is_excluded(path), "{path}");
    }
}

#[test]
fn a_stale_archive_is_excluded_at_any_depth() {
    for path in ["old.torchsnap", "nested/old.torchsnap"] {
        assert!(is_excluded(path), "{path}");
    }
}

#[test]
fn manifest_wasm_and_assets_are_included() {
    for path in [
        "manifest.toml",
        "gadget.wasm",
        "assets",
        "assets/bang.json",
        "migrations/001_init.sql",
        "README.md",
        "targets.txt",
        "src-notes.md",
        "Cargo.toml.orig",
    ] {
        assert!(!is_excluded(path), "{path}");
    }
}
