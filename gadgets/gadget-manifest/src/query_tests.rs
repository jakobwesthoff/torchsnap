// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::test_helpers::minimal;

#[test]
fn a_manifest_without_a_query_table_answers_the_root_search() {
    let manifest = Manifest::parse(&minimal("")).expect("parses");
    assert!(manifest.query.root);
}

#[test]
fn an_empty_query_table_answers_the_root_search() {
    let manifest = Manifest::parse(&minimal("[query]")).expect("parses");
    assert!(manifest.query.root);
}

#[test]
fn root_false_leaves_the_root_search() {
    let manifest = Manifest::parse(&minimal("[query]\nroot = false")).expect("parses");
    assert!(!manifest.query.root);
}

#[test]
fn root_true_answers_the_root_search() {
    let manifest = Manifest::parse(&minimal("[query]\nroot = true")).expect("parses");
    assert!(manifest.query.root);
}

#[test]
fn a_root_that_is_no_boolean_is_refused() {
    assert!(Manifest::parse(&minimal("[query]\nroot = \"no\"")).is_err());
}

#[test]
fn an_unknown_key_of_the_query_table_is_refused() {
    assert!(Manifest::parse(&minimal("[query]\nprefixes = [\"x\"]")).is_err());
}

#[test]
fn the_query_table_is_a_known_root_key() {
    let manifest = Manifest::parse(&minimal("[query]\nroot = false")).expect("parses");
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
}
