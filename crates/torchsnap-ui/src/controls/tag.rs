// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Tag`: a small outlined label, such as a permission.

use gpui::{App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, px};

use super::badge::Tone;
use crate::theme;

#[derive(IntoElement)]
pub struct Tag {
    text: SharedString,
    tone: Tone,
}

impl Tag {
    pub const HEIGHT: f32 = 20.0;

    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::default(),
        }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

impl RenderOnce for Tag {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (text, _) = self.tone.colours(&palette);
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
            .child(self.text)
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
        let height = laid_out_height(cx, || Tag::new("Network").into_any_element());
        assert_eq!(height, Tag::HEIGHT);
        let short = laid_out_width(cx, || Tag::new("Files"));
        let long = laid_out_width(cx, || Tag::new("Clipboard and files"));
        assert!(short < long && long < 680.0);
    }

    #[gpui::test]
    fn each_tone_outlines_the_tag_in_its_own_colour(cx: &mut TestAppContext) {
        for tone in [Tone::Neutral, Tone::Accent, Tone::Error] {
            let (_, cx) = probe(cx, move || {
                Tag::new("Network").tone(tone).into_any_element()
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
