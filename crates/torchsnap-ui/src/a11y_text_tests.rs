// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Element, accesskit::Node};

use super::*;

#[test]
fn a_text_node_is_keyed_by_its_owner_and_part() {
    let owner = ElementId::from("stat-row-memory");
    let node = text(&owner, "label", "Memory");
    assert_eq!(node.id(), Some(&ElementId::from((owner.clone(), "label"))));
    assert_eq!(node.text().as_ref(), "Memory");
}

#[test]
fn owners_and_parts_give_distinct_ids() {
    let a = ElementId::from("a");
    let b = ElementId::from("b");
    let ids = [
        text(&a, "label", "x").id().cloned(),
        text(&a, "value", "x").id().cloned(),
        text(&b, "label", "x").id().cloned(),
    ];
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[0], ids[2]);
    assert_ne!(ids[1], ids[2]);
}

#[test]
fn an_alert_is_a_node_named_by_its_string() {
    let alert = alert("failure", "Could not save");
    assert_eq!(Element::a11y_role(&alert), Some(Role::Alert));
    let mut node = Node::new(Role::Alert);
    Element::write_a11y_info(&alert, &mut node);
    assert_eq!(node.label(), Some("Could not save"));
}

#[test]
fn a_heading_is_a_named_node_with_a_level() {
    let heading = heading("title", 2, "Gadgets");
    assert_eq!(Element::a11y_role(&heading), Some(Role::Heading));
    let mut node = Node::new(Role::Heading);
    Element::write_a11y_info(&heading, &mut node);
    assert_eq!(node.label(), Some("Gadgets"));
    assert_eq!(node.level(), Some(2));
}
