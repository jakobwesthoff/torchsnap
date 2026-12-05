// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The title above one section of a list, at a fixed height so a list can
//! place every section and row by arithmetic before it lays any of them
//! out.

use crate::text::label::{StepStyled, TextStep};
use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme;

#[derive(IntoElement)]
pub struct SectionHeader {
    id: ElementId,
    title: SharedString,
}

impl SectionHeader {
    pub const HEIGHT: f32 = 28.0;

    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
        }
    }

    /// What the caller puts around the section's rows: a group named by
    /// the section's title, so a reader hears the title as it enters the
    /// section.
    pub fn group(title: impl Into<SharedString>) -> Accessible {
        Accessible::labelled(Role::Group, title)
    }

    /// The group around the rows says the title, so the header is left out
    /// of the tree and the title is not read twice.
    fn accessible(&self) -> Accessible {
        Accessible::new(Role::Group).hidden()
    }
}

impl RenderOnce for SectionHeader {
    /// The title sits on the header's bottom edge, next to the rows it
    /// heads, and starts where a row's icon starts.
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let accessible = self.accessible();
        accessible
            .apply(div().id(self.id))
            .flex_none()
            .h(px(Self::HEIGHT))
            .flex()
            .items_end()
            .pl(px(14.))
            .pr(px(20.))
            .pb(px(4.))
            .text_step(TextStep::Sm, &crate::theme::metrics(cx))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_secondary)
            .truncate()
            .child(self.title)
    }
}

#[cfg(test)]
#[path = "section_header_tests.rs"]
mod tests;
