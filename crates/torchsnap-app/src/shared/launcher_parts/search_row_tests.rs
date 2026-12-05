// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Element, accesskit::Node};

use super::*;

#[test]
fn the_escape_hint_is_a_group_that_says_what_the_key_does() {
    let hint = escape_hint("Close");
    assert_eq!(Element::a11y_role(&hint), Some(Role::Group));
    let mut node = Node::new(Role::Group);
    Element::write_a11y_info(&hint, &mut node);
    assert_eq!(node.label(), Some("Escape, Close"));
}

#[test]
fn the_escape_hint_says_what_escape_does_now() {
    let hint = escape_hint("Back to search");
    let mut node = Node::new(Role::Group);
    Element::write_a11y_info(&hint, &mut node);
    assert_eq!(node.label(), Some("Escape, Back to search"));
}

#[test]
fn the_hint_margin_keeps_the_value_the_mascot_anchors_were_tuned_with() {
    assert_eq!(HINT_CENTER_FROM_RIGHT, 35.2);
    assert_eq!(hint_margin(None), 0.0);
    assert_eq!(hint_margin(Some(48.0)), 48.0 - 35.2);
    // An anchor inside the padding does not push the hint right.
    assert_eq!(hint_margin(Some(10.0)), 0.0);
}
