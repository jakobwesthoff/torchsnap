// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `KeyCap`: one key of a shortcut, drawn as a small key.

use gpui::{
    App, BoxShadow, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, px,
};

use crate::assets::MONO_FONT_FAMILY;
use crate::theme;

#[derive(IntoElement)]
pub struct KeyCap {
    text: SharedString,
}

impl KeyCap {
    pub const HEIGHT: f32 = 20.0;
    /// A cap of a single glyph is square.
    pub const MIN_WIDTH: f32 = 20.0;

    /// A cap showing `text`: a glyph such as `⌘`, or a name such as `Esc`.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for KeyCap {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .h(px(Self::HEIGHT))
            .min_w(px(Self::MIN_WIDTH))
            .px(px(4.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.surface_inset)
            // A one-pixel lower edge makes the cap look raised.
            .shadow(vec![BoxShadow::new(px(0.), px(1.), palette.border)])
            .font_family(MONO_FONT_FAMILY)
            .text_size(px(11.))
            .line_height(px(16.))
            .text_color(palette.text_muted)
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::laid_out_width;
    use crate::test_support::laid_out_height;

    #[gpui::test]
    fn a_cap_takes_its_fixed_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || KeyCap::new("Esc").into_any_element());
        assert_eq!(height, KeyCap::HEIGHT);
    }

    #[gpui::test]
    fn a_single_glyph_cap_is_square(cx: &mut TestAppContext) {
        let width = laid_out_width(cx, || KeyCap::new("K"));
        assert_eq!(width, KeyCap::MIN_WIDTH);
    }

    #[gpui::test]
    fn a_name_makes_the_cap_wider(cx: &mut TestAppContext) {
        let glyph = laid_out_width(cx, || KeyCap::new("K"));
        let name = laid_out_width(cx, || KeyCap::new("Escape"));
        assert!(name > glyph, "{name} is not wider than {glyph}");
    }
}
