// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Section` layout component: a titled group of children in a rounded
//! card, with a hairline between neighbouring children. The section owns
//! the space between the card and what a child draws, so a child brings
//! no spacing of its own.

use crate::flex::v_flex;
use crate::text::label::ScaleStyled;
use gpui::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Stateful, Styled, Window, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::theme;

#[derive(IntoElement)]
pub struct Section {
    id: ElementId,
    title: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl Section {
    /// The height of the title and the gap below it.
    pub const TITLE_BLOCK_HEIGHT: f32 = 22.0;
    /// The border of the card, on each side.
    pub const BORDER: f32 = 1.0;
    /// The hairline between two children.
    pub const HAIRLINE: f32 = 1.0;
    /// The space between the card's side and a child.
    pub const INSET_X: f32 = 16.0;
    /// The space above and below a child, between it and the card's edge
    /// or the hairline.
    pub const INSET_Y: f32 = 10.0;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            children: Vec::new(),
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
        self.children.extend(elements);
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

        let mut body = v_flex()
            .overflow_hidden()
            .rounded(crate::theme::metrics(cx).radius_xl)
            .border(px(Self::BORDER))
            .border_color(palette.border)
            .bg(palette.surface);
        for (index, child) in self.children.into_iter().enumerate() {
            if index > 0 {
                body = body.child(div().flex_none().h(px(Self::HAIRLINE)).bg(palette.border));
            }
            // The hairline stays outside the frame so it spans the card.
            body = body.child(
                div()
                    .flex_none()
                    .px(px(Self::INSET_X))
                    .py(px(Self::INSET_Y))
                    .child(child),
            );
        }

        let mut section = div().id(self.id.clone()).flex().flex_col().flex_none();
        if let Some(title) = self.title {
            section = accessible(&title).apply(section).child(
                title_node(&self.id, title.clone())
                    .h(px(Self::TITLE_BLOCK_HEIGHT))
                    .px(px(4.))
                    .text_scale(TextSize::Sm, &crate::theme::metrics(cx))
                    .text_color(palette.text_muted),
            );
        }
        section.child(body)
    }
}

#[cfg(test)]
#[path = "section_tests.rs"]
mod tests;
