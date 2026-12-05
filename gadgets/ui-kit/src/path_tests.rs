// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn an_unkeyed_root_under_the_empty_start_is_its_position() {
    assert_eq!(child("", None, 0), "/#0");
}

#[test]
fn a_keyed_node_is_its_key_below_its_parent() {
    assert_eq!(child("/#0", Some("list"), 3), "/#0/list");
}

#[test]
fn a_key_cannot_spell_another_node_s_path() {
    assert_eq!(segment("a/b#1%"), "a%2Fb%231%25");
    assert_ne!(child("", Some("#0"), 1), child("", None, 0));
}

#[test]
fn a_key_path_joins_the_escaped_keys_and_skips_unkeyed_nodes() {
    let pane = key_path_child("", Some("pane"));
    assert_eq!(pane, "pane");
    assert_eq!(key_path_child(&pane, None), "pane");
    assert_eq!(key_path_child(&pane, Some("a/b")), "pane/a%2Fb");
}
