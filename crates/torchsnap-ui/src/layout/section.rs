// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Section` layout component: a titled group of rows in a rounded
//! card, with a hairline between neighbouring rows.

use gpui::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Stateful, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::theme;

#[derive(IntoElement)]
pub struct Section {
    id: ElementId,
    title: Option<SharedString>,
    rows: Vec<AnyElement>,
}

impl Section {
    /// The height of the title and the gap below it.
    pub const TITLE_BLOCK_HEIGHT: f32 = 22.0;
    /// The border of the card, on each side.
    pub const BORDER: f32 = 1.0;
    /// The hairline between two rows.
    pub const HAIRLINE: f32 = 1.0;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            rows: Vec::new(),
        }
    }

    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

/// A titled section is a group named by its title.
fn accessible(title: &SharedString) -> Accessible {
    Accessible::labelled(Role::Group, title.clone())
}

/// The title line of a section, a heading below the page title.
fn title_node(section: &ElementId, title: SharedString) -> Stateful<Div> {
    a11y_text::heading((section.clone(), "title"), 2, title)
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);

        let mut body = div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(10.))
            .border(px(Self::BORDER))
            .border_color(palette.border)
            .bg(palette.surface);
        for (index, row) in self.rows.into_iter().enumerate() {
            if index > 0 {
                body = body.child(div().flex_none().h(px(Self::HAIRLINE)).bg(palette.border));
            }
            body = body.child(row);
        }

        let mut section = div().id(self.id.clone()).flex().flex_col().flex_none();
        if let Some(title) = self.title {
            section = accessible(&title).apply(section).child(
                title_node(&self.id, title.clone())
                    .h(px(Self::TITLE_BLOCK_HEIGHT))
                    .px(px(4.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(palette.text_muted),
            );
        }
        section.child(body)
    }
}

#[cfg(test)]
mod tests {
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
}
