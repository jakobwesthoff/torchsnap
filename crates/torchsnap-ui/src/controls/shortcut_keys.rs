// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutKeys`: a key combination as key caps side by side.

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, px,
};

use super::key_cap::KeyCap;
use crate::a11y::{Accessible, Role};
use crate::keys::spoken_combo;

#[derive(IntoElement)]
pub struct ShortcutKeys {
    caps: Vec<SharedString>,
    /// The id of a row that is one node for assistive technology.
    spoken: Option<ElementId>,
}

impl ShortcutKeys {
    pub const HEIGHT: f32 = KeyCap::HEIGHT;

    /// One cap per entry of `caps`, in the order they are shown. The
    /// caller turns a combination into its caps (modifier glyphs, then
    /// the key), since this crate knows no shortcut syntax.
    pub fn new<T: Into<SharedString>>(caps: impl IntoIterator<Item = T>) -> Self {
        Self {
            caps: caps.into_iter().map(Into::into).collect(),
            spoken: None,
        }
    }

    /// Makes the row one group a reader says as the combination in words
    /// ("Command Shift R"), with the caps inside silent. A row inside a
    /// group that already names the combination stays silent as it is.
    #[must_use]
    pub fn spoken(mut self, id: impl Into<ElementId>) -> Self {
        self.spoken = Some(id.into());
        self
    }

    /// What the row tells assistive technology, if it is a node.
    fn accessible(&self) -> Option<Accessible> {
        self.spoken
            .as_ref()
            .map(|_| Accessible::labelled(Role::Group, spoken_combo(&self.caps, "")))
    }

    #[cfg(test)]
    pub(crate) fn caps(&self) -> &[SharedString] {
        &self.caps
    }
}

impl RenderOnce for ShortcutKeys {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let accessible = self.accessible();
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .children(self.caps.into_iter().map(KeyCap::new));
        match (accessible, self.spoken) {
            (Some(accessible), Some(id)) => accessible.apply(row.id(id)).into_any_element(),
            _ => row.into_any_element(),
        }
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
    fn a_spoken_row_is_a_group_named_by_the_combination_in_words() {
        let keys = ShortcutKeys::new(["⌘", "⇧", "R"]).spoken("keys");
        assert_eq!(
            keys.accessible(),
            Some(Accessible::labelled(Role::Group, "Command Shift R"))
        );
        assert_eq!(ShortcutKeys::new(["⌘"]).accessible(), None);
    }

    #[test]
    fn the_caps_keep_their_order() {
        let keys = ShortcutKeys::new(["⌘", "K"]);
        assert_eq!(keys.caps(), ["⌘", "K"]);
    }
}
