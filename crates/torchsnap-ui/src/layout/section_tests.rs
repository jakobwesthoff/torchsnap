// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext};

use super::*;
use crate::layout::row::Row;
use crate::test_support::laid_out_height;

fn rows(count: usize) -> Vec<AnyElement> {
    (0..count)
        .map(|index| Row::new(("row", index), "Label").into_any_element())
        .collect()
}

#[test]
fn the_title_of_a_section_is_a_level_two_heading_named_by_it() {
    use gpui::{Element, accesskit::Node};
    let title = title_node(&ElementId::from("startup"), "Startup".into());
    assert_eq!(title.a11y_role(), Some(Role::Heading));
    let mut node = Node::new(Role::Heading);
    title.write_a11y_info(&mut node);
    assert_eq!(node.label(), Some("Startup"));
    assert_eq!(node.level(), Some(2));
    let other = title_node(&ElementId::from("updates"), "Startup".into());
    assert_ne!(Element::id(&title), Element::id(&other));
}

#[gpui::test]
fn rows_stack_with_a_hairline_between_neighbours(cx: &mut TestAppContext) {
    for count in [1_usize, 2, 3] {
        let height = laid_out_height(cx, move || {
            Section::new("s").children(rows(count)).into_any_element()
        });
        let expected = 2.0 * Section::BORDER
            + count as f32 * Row::HEIGHT
            + (count - 1) as f32 * Section::HAIRLINE;
        assert_eq!(height, expected, "{count} rows");
    }
}

#[gpui::test]
fn a_title_adds_its_block_above_the_card(cx: &mut TestAppContext) {
    let without = laid_out_height(cx, || {
        Section::new("s").children(rows(2)).into_any_element()
    });
    let with = laid_out_height(cx, || {
        Section::new("s")
            .title("General")
            .children(rows(2))
            .into_any_element()
    });
    assert_eq!(with - without, Section::TITLE_BLOCK_HEIGHT);
}

#[test]
fn a_titled_section_is_a_group_named_by_its_title() {
    let group = accessible(&"General".into());
    assert_eq!(group.role, Role::Group);
    assert_eq!(group.label.as_deref(), Some("General"));
}

#[gpui::test]
fn an_empty_section_is_an_empty_card(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || Section::new("s").into_any_element());
    assert_eq!(height, 2.0 * Section::BORDER);
}
