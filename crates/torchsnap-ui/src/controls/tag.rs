// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Tag`: a small outlined label, such as a permission.

use gpui::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Text, Window,
    div, px,
};

use super::badge::Tone;
use crate::{a11y_text, theme};

#[derive(IntoElement)]
pub struct Tag {
    id: ElementId,
    text: SharedString,
    tone: Tone,
}

impl Tag {
    pub const HEIGHT: f32 = 20.0;

    /// `id` must differ from the id of every other tag in the window.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            tone: Tone::default(),
        }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

impl Tag {
    /// The text as a node of its own.
    fn text_node(&self) -> Text {
        a11y_text::text(&self.id, "text", self.text.clone())
    }
}

impl RenderOnce for Tag {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (text, _) = self.tone.colours(&palette);
        let text_node = self.text_node();
        let outline = match self.tone {
            Tone::Neutral => palette.border,
            Tone::Accent | Tone::Error => text.opacity(0.4),
        };
        div()
            .h(px(Self::HEIGHT))
            .px(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .border_color(outline)
            .text_color(text)
            .text_size(px(11.))
            .line_height(px(16.))
            .whitespace_nowrap()
            .child(text_node)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{laid_out_width, paints_border};
    use crate::test_support::{laid_out_height, probe};

    #[gpui::test]
    fn the_tag_takes_its_fixed_height_and_hugs_its_text(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || Tag::new("tag", "Network").into_any_element());
        assert_eq!(height, Tag::HEIGHT);
        let short = laid_out_width(cx, || Tag::new("tag", "Files"));
        let long = laid_out_width(cx, || Tag::new("tag", "Clipboard and files"));
        assert!(short < long && long < 680.0);
    }

    #[test]
    fn tags_with_different_ids_get_different_text_ids() {
        let a = Tag::new("tag-a", "Network");
        let b = Tag::new("tag-b", "Network");
        let (a, b) = (a.text_node(), b.text_node());
        assert_ne!(a.id(), b.id());
        assert_eq!(
            a.id(),
            Some(&ElementId::from((ElementId::from("tag-a"), "text")))
        );
        assert_eq!(a.text().as_ref(), "Network");
    }

    #[gpui::test]
    fn each_tone_outlines_the_tag_in_its_own_colour(cx: &mut TestAppContext) {
        for tone in [Tone::Neutral, Tone::Accent, Tone::Error] {
            let (_, cx) = probe(cx, move || {
                Tag::new("tag", "Network").tone(tone).into_any_element()
            });
            let palette = cx.update(|_, cx| theme::palette(cx));
            let (text, _) = tone.colours(&palette);
            let outline = match tone {
                Tone::Neutral => palette.border,
                _ => text.opacity(0.4),
            };
            assert!(paints_border(cx, outline), "{tone:?}");
        }
    }
}
