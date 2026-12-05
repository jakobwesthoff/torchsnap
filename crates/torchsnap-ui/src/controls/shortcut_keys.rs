// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutKeys`: a key combination as key caps side by side.

use gpui::{App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, px};

use super::key_cap::KeyCap;

#[derive(IntoElement)]
pub struct ShortcutKeys {
    caps: Vec<SharedString>,
}

impl ShortcutKeys {
    pub const HEIGHT: f32 = KeyCap::HEIGHT;

    /// One cap per entry of `caps`, in the order they are shown. The
    /// caller turns a combination into its caps (modifier glyphs, then
    /// the key), since this crate knows no shortcut syntax.
    pub fn new<T: Into<SharedString>>(caps: impl IntoIterator<Item = T>) -> Self {
        Self {
            caps: caps.into_iter().map(Into::into).collect(),
        }
    }

    #[cfg(test)]
    pub(crate) fn caps(&self) -> &[SharedString] {
        &self.caps
    }
}

impl RenderOnce for ShortcutKeys {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .children(self.caps.into_iter().map(KeyCap::new))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::laid_out_width;
    use crate::test_support::laid_out_height;

    #[gpui::test]
    fn the_row_is_as_high_as_its_caps(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || ShortcutKeys::new(["⌘", "⇧", "R"]).into_any_element());
        assert_eq!(height, ShortcutKeys::HEIGHT);
    }

    #[gpui::test]
    fn each_cap_adds_its_width_and_a_two_point_gap(cx: &mut TestAppContext) {
        let one = laid_out_width(cx, || ShortcutKeys::new(["⌘"]));
        let three = laid_out_width(cx, || ShortcutKeys::new(["⌘", "⇧", "R"]));
        assert_eq!(one, KeyCap::MIN_WIDTH);
        assert_eq!(three, 3.0 * KeyCap::MIN_WIDTH + 2.0 * 2.0);
    }

    #[test]
    fn the_caps_keep_their_order() {
        let keys = ShortcutKeys::new(["⌘", "K"]);
        assert_eq!(keys.caps(), ["⌘", "K"]);
    }
}
