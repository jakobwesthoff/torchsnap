// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Static text that assistive technology can read.
//!
//! GPUI draws a plain string child as text without an id, and only
//! elements with an id and a role reach the accessibility tree. A
//! [`Text`] with an id becomes a `Role::Label` node whose value is the
//! string, and draws exactly like the plain string.
//!
//! GPUI's `text!` macro derives the id from its source location, so a
//! call inside a function that several owners share would give every owner
//! the same id. In a debug build the second node panics, in a release
//! build it is dropped from the tree. The helpers here take the owner's id
//! instead and derive the text's id from it.

use gpui::{
    Div, ElementId, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Text,
};

use crate::a11y::Role;

/// A text node for `string`, with the id `part` below `owner`. Give each
/// string of one owner its own `part`.
pub fn text(
    owner: &ElementId,
    part: impl Into<SharedString>,
    string: impl Into<SharedString>,
) -> Text {
    Text::new((owner.clone(), part).into(), string.into())
}

/// A heading of `level` (1 is the top). The heading is one node whose name
/// is the string, as a button is named by its label, so a reader says
/// "heading level 2, Settings" and a rotor lists it.
pub fn heading(
    id: impl Into<ElementId>,
    level: usize,
    string: impl Into<SharedString>,
) -> Stateful<Div> {
    let string: SharedString = string.into();
    heading_node(id, level, string.clone()).child(string)
}

/// The heading node without content, for a heading whose visible text is
/// styled by the caller. `name` is what a reader says.
pub fn heading_node(
    id: impl Into<ElementId>,
    level: usize,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    gpui::div()
        .id(id)
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(name)
}

/// A line that interrupts a reader, such as an error under a field. The
/// node is named by the string, as a heading is.
pub fn alert(id: impl Into<ElementId>, string: impl Into<SharedString>) -> Stateful<Div> {
    let string: SharedString = string.into();
    gpui::div()
        .id(id)
        .role(Role::Alert)
        .aria_label(string.clone())
        .child(string)
}

#[cfg(test)]
mod tests {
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
}
