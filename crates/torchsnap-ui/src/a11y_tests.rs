// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{InteractiveElement, IntoElement, ParentElement, Styled, TestAppContext, div};

use super::*;
use crate::test_support::laid_out_height;
use crate::traits::{Disableable, Selectable};

#[test]
fn a_labelled_control_carries_its_label() {
    let close = Accessible::labelled(Role::Button, "Close");
    assert_eq!(close.role, Role::Button);
    assert_eq!(
        close.label.as_ref().map(SharedString::as_ref),
        Some("Close")
    );
    assert_eq!(Accessible::new(Role::Switch).label, None);
}

#[test]
fn a_valued_control_carries_its_value_next_to_its_label() {
    let level = Accessible::labelled(Role::ComboBox, "Level").valued("Warnings");
    assert_eq!(level.label.as_deref(), Some("Level"));
    assert_eq!(level.value.as_deref(), Some("Warnings"));
    assert_eq!(Accessible::new(Role::Button).value, None);
}

#[test]
fn a_described_control_carries_its_description() {
    let undo = Accessible::labelled(Role::Button, "Undo").described("Takes the change back");
    assert_eq!(undo.label.as_deref(), Some("Undo"));
    assert_eq!(undo.description.as_deref(), Some("Takes the change back"));
    assert_eq!(Accessible::new(Role::Button).description, None);
}

#[test]
fn an_item_in_a_set_carries_its_position_and_the_size() {
    let row = Accessible::new(Role::ListItem).in_set(3, 120);
    assert_eq!(row.in_set, Some((3, 120)));
    assert_eq!(Accessible::new(Role::ListItem).in_set, None);
}

#[test]
fn modal_and_hidden_are_written_onto_the_node() {
    use gpui::accesskit::Node;
    let mut node = Node::new(Role::Dialog);
    Accessible::labelled(Role::Dialog, "Install").write_node(&mut node);
    assert!(!node.is_modal() && !node.is_hidden());
    Accessible::labelled(Role::Dialog, "Install")
        .modal()
        .write_node(&mut node);
    assert!(node.is_modal() && !node.is_hidden());
    let mut node = Node::new(Role::Group);
    Accessible::new(Role::Group).hidden().write_node(&mut node);
    assert!(node.is_hidden() && !node.is_modal());
}

#[test]
fn the_disabled_flag_is_written_onto_the_node() {
    use gpui::accesskit::Node;
    let mut node = Node::new(Role::Button);
    Accessible::labelled(Role::Button, "Save").write_node(&mut node);
    assert!(!node.is_disabled());
    Accessible::labelled(Role::Button, "Save")
        .disabled(true)
        .write_node(&mut node);
    assert!(node.is_disabled());
}

#[test]
fn a_flag_that_is_set_and_cleared_writes_nothing() {
    let description = Accessible::new(Role::Button).disabled(true).disabled(false);
    assert!(!description.writes_node_flags());
    assert_eq!(description, Accessible::new(Role::Button));
}

#[test]
fn a_node_is_written_for_modal_hidden_or_disabled_only() {
    assert!(!Accessible::new(Role::Group).writes_node_flags());
    assert!(Accessible::new(Role::Dialog).modal().writes_node_flags());
    assert!(Accessible::new(Role::Group).hidden().writes_node_flags());
    assert!(
        Accessible::new(Role::Button)
            .disabled(true)
            .writes_node_flags()
    );
}

#[test]
fn a_live_region_is_written_onto_the_node_as_polite() {
    use gpui::accesskit::{Live, Node};
    let mut node = Node::new(Role::Status);
    Accessible::new(Role::Status).write_node(&mut node);
    assert_eq!(node.live(), None);
    Accessible::new(Role::Status).live().write_node(&mut node);
    assert_eq!(node.live(), Some(Live::Polite));
    assert!(!node.is_hidden());
}

#[test]
fn a_live_region_needs_the_node_flags() {
    assert!(Accessible::new(Role::Status).live().writes_node_flags());
}

/// macOS announces a live node only when it has a value, and a hidden
/// node never reaches the reader, so an announcement carries its text
/// as the value and is not hidden.
#[test]
fn an_announcement_is_a_visible_polite_status_holding_its_text() {
    let announcement = Accessible::announcement("3 results");
    assert_eq!(announcement.role, Role::Status);
    assert_eq!(announcement.value.as_deref(), Some("3 results"));
    assert!(announcement.live);
    assert!(!announcement.hidden);
    assert_eq!(announcement.label, None);
}

#[test]
fn a_selected_description_keeps_unset_apart_from_not_selected() {
    let unset = Accessible::new(Role::Tab);
    assert_eq!(unset.selected, None);
    assert!(!unset.is_selected());
    let chosen = Accessible::new(Role::Tab).selected(true);
    assert_eq!(chosen.selected, Some(true));
    assert!(chosen.is_selected());
    let other = Accessible::new(Role::Tab).selected(false);
    assert_eq!(other.selected, Some(false));
    assert!(!other.is_selected());
}

#[test]
fn an_expanded_description_keeps_unset_apart_from_collapsed() {
    assert_eq!(Accessible::new(Role::Button).expanded, None);
    let open = Accessible::new(Role::Button).expanded(true);
    let shut = Accessible::new(Role::Button).expanded(false);
    assert_eq!((open.expanded, shut.expanded), (Some(true), Some(false)));
}

#[test]
fn a_toggled_description_keeps_unset_apart_from_off() {
    assert_eq!(Accessible::new(Role::RadioButton).toggled, None);
    let on = Accessible::new(Role::RadioButton).toggled(true);
    let off = Accessible::new(Role::RadioButton).toggled(false);
    assert_eq!((on.toggled, off.toggled), (Some(true), Some(false)));
}

#[test]
fn a_placeholdered_control_carries_its_hint() {
    let search = Accessible::labelled(Role::TextInput, "Search").placeholdered("Type to search");
    assert_eq!(search.placeholder.as_deref(), Some("Type to search"));
    assert_eq!(Accessible::new(Role::TextInput).placeholder, None);
}

#[gpui::test]
fn applying_keeps_the_element_as_it_lays_out(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Accessible::labelled(Role::Button, "Close")
            .apply(div().id("close").h_4().child("x"))
            .into_any_element()
    });
    assert_eq!(height, 16.0);
}
