// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `KeyCap`: one key of a shortcut, drawn as a small key.

use crate::text::label::ScaleStyled;
use gpui::{
    App, BoxShadow, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y::{Accessible, Role};
use crate::assets::{FONT_FAMILY, MONO_FONT_FAMILY};
use crate::theme;

#[derive(IntoElement)]
pub struct KeyCap {
    text: SharedString,
    /// The id of a cap that is a node of its own for assistive
    /// technology, and the words it is said as.
    spoken: Option<(ElementId, SharedString)>,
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

    /// Makes the cap a node that a reader says as `words`, the key's name
    /// ("Command" for `⌘`), instead of the glyph. A cap inside a group
    /// that already names the whole combination stays silent, so the
    /// glyphs are not read twice.
    #[must_use]
    pub fn spoken(mut self, id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        self.spoken = Some((id.into(), words.into()));
        self
    }

    /// What the cap tells assistive technology, if it is a node.
    fn accessible(&self) -> Option<Accessible> {
        self.spoken
            .as_ref()
            .map(|(_, words)| Accessible::labelled(Role::Label, words.to_string()))
    }
}

/// Geist Mono lacks `⌘`, `⌥` and `⌃`, and each platform fills the gap from
/// a different system font, so the caps differ in look and width between
/// them. Inter is embedded and has every symbol of a cap. A cap with any
/// non-ASCII text uses it, so the glyphs of one group (`⌘⇧R`) come from
/// one font. Callers pass one glyph or one name per cap; a mixed text such
/// as `⌘K` goes to Inter as a whole. Letters, digits and names stay in
/// Geist Mono.
fn cap_font(text: &str) -> &'static str {
    if text.is_ascii() {
        MONO_FONT_FAMILY
    } else {
        FONT_FAMILY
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
            .rounded(crate::theme::metrics(cx).radius_sm)
            .border_1()
            .border_color(palette.border)
            .bg(palette.surface_subtle)
            // A one-pixel lower edge makes the cap look raised.
            .shadow(vec![BoxShadow::new(px(0.), px(1.), palette.border)])
            .font_family(cap_font(&self.text))
            .text_scale(TextSize::Xs, &crate::theme::metrics(cx))
            .text_color(palette.text_muted)
            .child(self.text);
        match (accessible, self.spoken) {
            (Some(accessible), Some((id, _))) => accessible.apply(cap.id(id)).into_any_element(),
            _ => cap.into_any_element(),
        }
    }
}

#[cfg(test)]
#[path = "key_cap_tests.rs"]
mod tests;
