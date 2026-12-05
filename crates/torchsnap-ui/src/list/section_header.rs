// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The title above one section of a list, at a fixed height so a list can
//! place every section and row by arithmetic before it lays any of them
//! out.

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
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_secondary)
            .truncate()
            .child(self.title)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext};

    use super::*;
    use crate::a11y::Role;
    use crate::test_support::laid_out_height;

    #[gpui::test]
    fn a_section_header_is_28_points_high(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            SectionHeader::new("header", "Yesterday").into_any_element()
        });
        assert_eq!(height, SectionHeader::HEIGHT);
        assert_eq!(SectionHeader::HEIGHT, 28.0);
    }

    /// The caller names the group around the section's rows with the
    /// title, so the header itself stays out of what a reader walks and
    /// the title is heard once, on entering the group.
    #[test]
    fn the_header_is_left_to_the_group_it_names() {
        let header = SectionHeader::new("header", "Yesterday");
        let accessible = header.accessible();
        assert!(accessible.hidden);
        assert_eq!(SectionHeader::group("Yesterday").role, Role::Group);
        assert_eq!(
            SectionHeader::group("Yesterday").label.as_deref(),
            Some("Yesterday")
        );
    }
}
