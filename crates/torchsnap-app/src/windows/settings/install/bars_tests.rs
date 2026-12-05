// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_drop_line_is_a_text_node_below_the_drop_zone() {
    use gpui::{Element, accesskit::Node};

    let line = drop_text();
    assert_eq!(line.text().as_ref(), "Drop a .torchsnap file here, or");
    assert_eq!(
        Element::a11y_role(&line),
        Some(torchsnap_ui::a11y::Role::Label)
    );
    let mut node = Node::new(torchsnap_ui::a11y::Role::Label);
    Element::write_a11y_info(&line, &mut node);
    assert_eq!(node.value(), Some("Drop a .torchsnap file here, or"));
    assert_eq!(
        line.id(),
        Some(&ElementId::from((ElementId::from("install-drop"), "text")))
    );
}

#[test]
fn the_restart_text_counts_the_changes() {
    assert_eq!(restart_text(1), "1 change applies after a restart");
    assert_eq!(restart_text(3), "3 changes apply after a restart");
}
