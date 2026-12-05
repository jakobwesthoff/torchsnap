// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `KeyCap`: one key of a shortcut, drawn as a small key.

use gpui::{
    App, BoxShadow, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::assets::MONO_FONT_FAMILY;
use crate::theme;

/// How a key cap is said: the glyphs of the modifiers and arrows have
/// names a reader would otherwise skip or mangle.
pub(crate) fn spoken_cap(cap: &str) -> &str {
    match cap {
        "⌃" => "Control",
        "⌥" => "Option",
        "⇧" => "Shift",
        "⌘" => "Command",
        "↑" => "Up Arrow",
        "↓" => "Down Arrow",
        "←" => "Left Arrow",
        "→" => "Right Arrow",
        "↵" => "Return",
        "⇥" => "Tab",
        "⌫" => "Delete",
        "⌦" => "Forward Delete",
        other => other,
    }
}

/// The combination as words, `not set` for none.
pub(crate) fn spoken_combo<S: AsRef<str>>(caps: &[S]) -> String {
    if caps.is_empty() {
        return "not set".to_owned();
    }
    caps.iter()
        .map(|cap| spoken_cap(cap.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(IntoElement)]
pub struct KeyCap {
    text: SharedString,
    /// The id of a cap that is a node of its own for assistive technology.
    spoken: Option<ElementId>,
}

impl KeyCap {
    pub const HEIGHT: f32 = 20.0;
    /// A cap of a single glyph is square.
    pub const MIN_WIDTH: f32 = 20.0;

    /// A cap showing `text`: a glyph such as `⌘`, or a name such as `Esc`.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            spoken: None,
        }
    }

    /// Makes the cap a node that a reader says by the key's name
    /// ("Command" for `⌘`) instead of the glyph. A cap inside a group
    /// that already names the whole combination stays silent, so the
    /// glyphs are not read twice.
    pub fn spoken(mut self, id: impl Into<ElementId>) -> Self {
        self.spoken = Some(id.into());
        self
    }

    /// What the cap tells assistive technology, if it is a node.
    fn accessible(&self) -> Option<Accessible> {
        self.spoken
            .as_ref()
            .map(|_| Accessible::labelled(Role::Label, spoken_cap(&self.text).to_owned()))
    }
}

impl RenderOnce for KeyCap {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let accessible = self.accessible();
        let cap = div()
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
            .child(self.text);
        match (accessible, self.spoken) {
            (Some(accessible), Some(id)) => accessible.apply(cap.id(id)).into_any_element(),
            _ => cap.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::laid_out_width;
    use crate::test_support::laid_out_height;

    #[test]
    fn glyphs_are_said_by_the_name_of_the_key() {
        assert_eq!(spoken_cap("⌘"), "Command");
        assert_eq!(spoken_cap("K"), "K");
        assert_eq!(spoken_combo(&["⌘", "⇧", "R"]), "Command Shift R");
        assert_eq!(spoken_combo::<&str>(&[]), "not set");
    }

    #[test]
    fn a_spoken_cap_is_a_label_named_by_its_key_and_a_plain_cap_is_silent() {
        let cap = KeyCap::new("⌘").spoken("cap");
        assert_eq!(
            cap.accessible(),
            Some(Accessible::labelled(Role::Label, "Command"))
        );
        assert_eq!(KeyCap::new("⌘").accessible(), None);
    }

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
