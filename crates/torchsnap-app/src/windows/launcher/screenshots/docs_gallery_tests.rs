// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gallery shows only trees a gadget may send: a tree the host's check
//! refuses fails the scene instead of becoming a picture.

use super::*;

/// A scene whose view is `tree`, opened by the prefix `bad `.
fn scene_of(tree: fn() -> Tree) -> GalleryScene {
    GalleryScene::new("refused", "bad ", "bad ", tree)
}

/// A `div` that holds nothing, under `key`.
fn keyed(key: &str) -> Tree {
    Tree::from(DivProps {
        key: Some(key.to_owned()),
        ..DivProps::default()
    })
}

/// A column with `children`, the root a view's tree must have.
fn view_of(children: Vec<Tree>) -> Tree {
    stacked(0.0, children)
}

fn duplicate_keys() -> Tree {
    view_of(vec![keyed("same"), keyed("same")])
}

fn overlong_key() -> Tree {
    view_of(vec![keyed(&"k".repeat(5_000))])
}

#[test]
#[ignore = "renders a picture; `just docs-gallery` runs it"]
#[should_panic(expected = "used by an earlier sibling")]
fn docs_gallery_refuses_two_siblings_under_one_key() {
    picture(WindowAppearance::Light, &scene_of(duplicate_keys));
}

#[test]
#[ignore = "renders a picture; `just docs-gallery` runs it"]
#[should_panic(expected = "a key is 1 to")]
fn docs_gallery_refuses_a_key_over_the_limit() {
    picture(WindowAppearance::Light, &scene_of(overlong_key));
}

#[test]
fn a_tree_a_gadget_may_send_passes_the_check() {
    let tree = view_of(vec![keyed("first"), keyed("second")]);
    assert!(checked_with_markdown(&tree).is_ok());
}

#[test]
fn the_check_names_the_duplicate_key_in_its_refusal() {
    let Err(refusal) = checked_with_markdown(&duplicate_keys()) else {
        panic!("two siblings under one key are refused");
    };
    assert!(
        refusal.contains("the key \"same\" is used by an earlier sibling"),
        "{refusal}"
    );
}

#[test]
fn the_check_names_the_key_limit_in_its_refusal() {
    let Err(refusal) = checked_with_markdown(&overlong_key()) else {
        panic!("a key over the limit is refused");
    };
    assert!(refusal.contains("a key is 1 to"), "{refusal}");
}
