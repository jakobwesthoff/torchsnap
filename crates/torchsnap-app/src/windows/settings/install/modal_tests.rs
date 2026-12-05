// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn every_string_of_a_review_is_a_node_with_its_own_id() {
    let nodes = Nodes::new(&InstallRequestId::new("req-1"));
    let first = nodes.text("Weather 1.0");
    let second = nodes.text("Weather 1.0");
    assert!(first.id().is_some(), "the text has no id");
    assert_ne!(first.id(), second.id());
    assert_eq!(first.text().as_ref(), "Weather 1.0");
}

#[test]
fn two_tags_with_the_same_label_get_different_ids() {
    let nodes = Nodes::new(&InstallRequestId::new("req-1"));
    assert_ne!(nodes.tag_id(), nodes.tag_id());
}

#[test]
fn the_ids_of_texts_and_tags_come_from_one_counter() {
    let nodes = Nodes::new(&InstallRequestId::new("req-1"));
    let text = nodes.text("a");
    let id = nodes.tag_id();
    let next = nodes.text("b");
    assert_ne!(text.id(), next.id());
    assert_eq!(
        id,
        ElementId::from(SharedString::from("install-review-text-req-1-tag-1"))
    );
    assert_eq!(
        next.id(),
        Some(&ElementId::from((nodes.owner.clone(), "text-2")))
    );
}

#[test]
fn two_requests_never_share_an_id() {
    let a = Nodes::new(&InstallRequestId::new("req-1")).text("x");
    let b = Nodes::new(&InstallRequestId::new("req-2")).text("x");
    assert_ne!(a.id(), b.id());
}

#[test]
fn the_body_limit_is_raised_only_inside_the_call_that_asks_for_it() {
    let outside = || RAISED_BODY_LIMIT.with(std::cell::Cell::get);
    assert_eq!(outside(), None);

    let inside = with_body_height_limit(900.0, outside);

    assert_eq!(inside, Some(900.0));
    assert_eq!(outside(), None);
}
