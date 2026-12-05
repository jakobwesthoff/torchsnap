// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The model crate's matcher costs a gadget its code only when the gadget
//! asks for it, with `ui::filter_list` over a view's list or with
//! `ui::rank` over its search rows. Fixtures built with the shipped release profile tell:
//! one for each way in, one that asks for neither. The shipped profile
//! keeps the `name` section, so a function of the matcher shows up there
//! by its name.

use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn wasm(fixture: &str, file: &str) -> Vec<u8> {
    let path = fixtures().join(fixture).join(file);
    std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "{} is not built ({error}); run `just build-test-fixtures`",
            path.display()
        )
    })
}

/// Whether the build holds a function of the matcher: the model crate's
/// `filter_items`, or a function inside a module of `nucleo-matcher`.
///
/// In a v0-mangled name a path into a crate is the crate's name followed
/// by the length of the next name, so `14nucleo_matcher7pattern` is in the
/// matcher's `pattern` module. The bare crate name is not enough: the
/// linker shares a generic of the standard library that the matcher
/// instantiated first, such as a vector's growth, under a name that ends
/// in the matcher crate, in a build that runs none of its code.
fn holds_matcher(built: &[u8]) -> bool {
    let crate_path = b"14nucleo_matcher";
    let into_crate = built
        .windows(crate_path.len() + 1)
        .any(|window| window.starts_with(crate_path) && window[crate_path.len()].is_ascii_digit());
    into_crate || built.windows(14).any(|window| window == b"12filter_items")
}

#[test]
fn a_gadget_that_asks_for_the_matcher_carries_it() {
    // The positive control: a build that dropped the names would pass the
    // negative test below without proving anything.
    let built = wasm("collection-gadget", "collection_gadget.wasm");
    assert!(holds_matcher(&built));
}

#[test]
fn a_gadget_that_ranks_its_search_rows_carries_the_matcher() {
    let built = wasm("rank-gadget", "rank_gadget.wasm");
    assert!(holds_matcher(&built));
}

#[test]
fn a_gadget_that_never_asks_for_the_matcher_links_none_of_it() {
    let built = wasm("collection-plain-gadget", "collection_plain_gadget.wasm");
    assert!(!holds_matcher(&built));
}

/// The `[profile.release]` table of a Cargo manifest.
fn release_profile(manifest: &Path) -> toml::Value {
    let text = std::fs::read_to_string(manifest).expect("the manifest reads");
    let parsed: toml::Table = text.parse().expect("the manifest parses");
    parsed
        .get("profile")
        .and_then(|profile| profile.get("release"))
        .cloned()
        .unwrap_or_else(|| panic!("{} has no [profile.release]", manifest.display()))
}

#[test]
fn the_fixtures_build_with_the_profile_gadgets_ship_with() {
    let shipped =
        release_profile(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets/Cargo.toml"));
    for fixture in [
        "collection-gadget",
        "collection-plain-gadget",
        "rank-gadget",
    ] {
        assert_eq!(
            release_profile(&fixtures().join(fixture).join("Cargo.toml")),
            shipped,
            "{fixture}"
        );
    }
}
