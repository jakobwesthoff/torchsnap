// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, Styled, TestAppContext, div, px};

use super::*;
use crate::layout::row::Row;
use crate::layout::row_note::RowNote;
use crate::test_support::{laid_out_height, probe};

/// A child of a known size that reports its bounds.
fn block(selector: &'static str) -> AnyElement {
    div()
        .debug_selector(move || selector.into())
        .w(px(100.))
        .h(px(30.))
        .into_any_element()
}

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

#[gpui::test]
fn a_child_stands_in_the_sections_inset(cx: &mut TestAppContext) {
    let (card, cx) = probe(cx, || {
        Section::new("s").child(block("child")).into_any_element()
    });
    let child = cx.debug_bounds("child").expect("the child is marked");
    let inner_left = card.left() + px(Section::BORDER);
    let inner_top = card.top() + px(Section::BORDER);
    assert_eq!(child.left() - inner_left, px(Section::INSET_X));
    assert_eq!(child.top() - inner_top, px(Section::INSET_Y));
    assert_eq!(
        card.bottom() - child.bottom(),
        px(Section::INSET_Y + Section::BORDER)
    );
}

#[gpui::test]
fn the_hairline_spans_the_card_between_two_frames(cx: &mut TestAppContext) {
    let (card, cx) = probe(cx, || {
        Section::new("s")
            .child(block("first"))
            .child(block("second"))
            .into_any_element()
    });
    let first = cx.debug_bounds("first").expect("the first is marked");
    let second = cx.debug_bounds("second").expect("the second is marked");
    // Both frames end 10 pt below their child and begin 10 pt above the
    // next one, with the 1 pt hairline between them.
    let gap = second.top() - first.bottom();
    assert_eq!(gap, px(2.0 * Section::INSET_Y + Section::HAIRLINE));
    assert_eq!(
        card.size.height,
        px(2.0 * Section::BORDER + 2.0 * (30. + 2.0 * Section::INSET_Y) + Section::HAIRLINE)
    );
}

#[gpui::test]
fn a_note_has_the_inset_above_and_below(cx: &mut TestAppContext) {
    let (card, cx) = probe(cx, || {
        Section::new("s")
            .child(RowNote::new("note", "Could not save", gpui::black()))
            .into_any_element()
    });
    let text = cx
        .debug_bounds(RowNote::TEXT_SELECTOR)
        .expect("the note marks its text");
    assert_eq!(
        text.top() - card.top(),
        px(Section::BORDER + Section::INSET_Y)
    );
    assert_eq!(
        card.bottom() - text.bottom(),
        px(Section::BORDER + Section::INSET_Y)
    );
    assert_eq!(
        text.left() - card.left(),
        px(Section::BORDER + Section::INSET_X)
    );
}

#[gpui::test]
fn a_row_with_a_description_is_as_high_as_before_the_inset_moved(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Section::new("s")
            .child(Row::new("r", "Label").description("What it does"))
            .into_any_element()
    });
    assert_eq!(height, 2.0 * Section::BORDER + Row::HEIGHT_WITH_DESCRIPTION);
}

#[gpui::test]
fn a_row_with_a_tall_control_grows_by_the_inset(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Section::new("s")
            .child(Row::new("r", "Label").control(div().w(px(40.)).h(px(80.))))
            .into_any_element()
    });
    assert_eq!(height, 2.0 * Section::BORDER + 80. + 2.0 * Section::INSET_Y);
}
