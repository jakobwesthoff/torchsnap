// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The archive holds what the host loads and none of what only builds it.

mod common;

use std::fs;

use common::{Sandbox, member_bytes, members, write};
use torchsnap_gadget_tool::Error;
use torchsnap_gadget_tool::pack::pack;

/// A gadget directory the way `just build-gadget` leaves one: sources and
/// build files next to what ships.
fn built_gadget(sandbox: &Sandbox) -> std::path::PathBuf {
    let dir = sandbox.root.join("gadgets/demo");
    write(&dir.join("manifest.toml"), "[gadget]\nid = \"demo\"\n");
    write(&dir.join("demo.wasm"), b"\0asm");
    write(&dir.join("README.md"), "docs");
    write(&dir.join("assets/bang.json"), "[]");
    write(&dir.join("assets/src/keep.txt"), "kept");
    write(&dir.join("migrations/001_init.sql"), "select 1;");
    write(&dir.join("Cargo.toml"), "[package]");
    write(&dir.join("Cargo.lock"), "lock");
    write(&dir.join(".gitignore"), "target");
    write(&dir.join("src/lib.rs"), "// source");
    write(&dir.join("target/debug/x"), "artifact");
    write(&dir.join(".git/HEAD"), "ref");
    write(&dir.join("old.torchsnap"), "stale archive");
    write(&dir.join("assets/nested.torchsnap"), "stale archive");
    dir
}

#[test]
fn the_archive_holds_what_ships_and_none_of_the_build_inputs() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    let archive = sandbox.root.join("gadgets/demo.torchsnap");
    let packed = pack(&dir, &archive).expect("packs");
    let expected = [
        "README.md",
        "assets/",
        "assets/bang.json",
        "assets/src/",
        "assets/src/keep.txt",
        "demo.wasm",
        "manifest.toml",
        "migrations/",
        "migrations/001_init.sql",
    ];
    assert_eq!(packed, expected);
    assert_eq!(members(&archive), expected);
}

#[test]
fn members_carry_the_bytes_of_their_files() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    let archive = sandbox.root.join("demo.torchsnap");
    pack(&dir, &archive).expect("packs");
    assert_eq!(member_bytes(&archive, "demo.wasm"), b"\0asm");
    assert_eq!(member_bytes(&archive, "assets/src/keep.txt"), b"kept");
}

#[test]
fn a_stale_archive_is_replaced_not_updated() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    let archive = sandbox.root.join("demo.torchsnap");
    pack(&dir, &archive).expect("packs");
    fs::remove_file(dir.join("README.md")).expect("removed");
    pack(&dir, &archive).expect("packs again");
    assert!(!members(&archive).contains(&"README.md".to_owned()));
}

#[test]
fn an_empty_directory_is_a_member() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    fs::create_dir_all(dir.join("empty")).expect("created");
    let archive = sandbox.root.join("demo.torchsnap");
    pack(&dir, &archive).expect("packs");
    assert!(members(&archive).contains(&"empty/".to_owned()));
}

#[test]
fn the_same_files_pack_to_the_same_bytes() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    let first = sandbox.root.join("first.torchsnap");
    let second = sandbox.root.join("second.torchsnap");
    pack(&dir, &first).expect("packs");
    pack(&dir, &second).expect("packs again");
    assert_eq!(
        fs::read(first).expect("read"),
        fs::read(second).expect("read")
    );
}

#[test]
fn packing_leaves_no_temporary_file_beside_the_archive() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    let archive = sandbox.root.join("out/demo.torchsnap");
    fs::create_dir_all(archive.parent().expect("parent")).expect("created");
    pack(&dir, &archive).expect("packs");
    let names: Vec<_> = fs::read_dir(archive.parent().expect("parent"))
        .expect("listed")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["demo.torchsnap"]);
}

#[cfg(unix)]
#[test]
fn a_symlinked_file_is_stored_as_its_content() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    std::os::unix::fs::symlink(dir.join("README.md"), dir.join("LINK.md")).expect("linked");
    let archive = sandbox.root.join("demo.torchsnap");
    pack(&dir, &archive).expect("packs");
    assert_eq!(member_bytes(&archive, "LINK.md"), b"docs");
}

#[test]
fn a_missing_directory_is_a_read_error() {
    let sandbox = Sandbox::new();
    let error = pack(
        &sandbox.root.join("absent"),
        &sandbox.root.join("x.torchsnap"),
    )
    .expect_err("no directory");
    assert!(matches!(error, Error::Read { .. }), "{error}");
}

#[test]
fn an_archive_that_cannot_be_written_is_a_write_error() {
    let sandbox = Sandbox::new();
    let dir = built_gadget(&sandbox);
    let error =
        pack(&dir, &sandbox.root.join("no/such/parent/x.torchsnap")).expect_err("no parent");
    assert!(matches!(error, Error::Write { .. }), "{error}");
}

/// The tree and the members `zip -r . -x 'target/*' 'Cargo.toml' ...` made
/// for the recipe this tool replaced, recorded once with the real `zip`.
#[test]
fn the_members_are_those_the_zip_recipe_made() {
    let sandbox = Sandbox::new();
    let dir = sandbox.root.join("demo");
    for file in [
        "manifest.toml",
        "demo.wasm",
        "README.md",
        "assets/bang.json",
        "assets/src/keep.txt",
        "migrations/001.sql",
        "Cargo.toml",
        "Cargo.lock",
        ".gitignore",
        "src/lib.rs",
        "target/debug/x",
        ".git/HEAD",
        "old.torchsnap",
        "assets/nested.torchsnap",
        "nested/target/z",
        "nested/Cargo.toml",
    ] {
        write(&dir.join(file), "x");
    }
    fs::create_dir_all(dir.join("empty")).expect("created");
    let archive = sandbox.root.join("demo.torchsnap");
    pack(&dir, &archive).expect("packs");
    let mut packed = members(&archive);
    packed.sort();
    assert_eq!(
        packed,
        [
            "README.md",
            "assets/",
            "assets/bang.json",
            "assets/src/",
            "assets/src/keep.txt",
            "demo.wasm",
            "empty/",
            "manifest.toml",
            "migrations/",
            "migrations/001.sql",
            "nested/",
            "nested/Cargo.toml",
            "nested/target/",
            "nested/target/z",
        ]
    );
}
