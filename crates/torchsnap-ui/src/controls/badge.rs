// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Badge`: a small filled label, such as the source of a gadget.

use gpui::{
    App, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, px,
};

use crate::theme::{self, Palette};

/// The colour a badge or tag is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Error,
}

impl Tone {
    /// The text colour and the faint tint of the same hue.
    pub(crate) fn colours(self, palette: &Palette) -> (Hsla, Hsla) {
        let text = match self {
            Tone::Neutral => palette.text_secondary,
            Tone::Accent => palette.accent,
            Tone::Error => palette.error,
        };
        (text, text.opacity(0.15))
    }
}

#[derive(IntoElement)]
pub struct Badge {
    text: SharedString,
    tone: Tone,
}

impl Badge {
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

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (text, tint) = self.tone.colours(&theme::palette(cx));
        div()
            .h(px(Self::HEIGHT))
            .px(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(4.))
            .bg(tint)
            .text_color(text)
            .text_size(px(11.))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{laid_out_width, paints_background};
    use crate::test_support::{laid_out_height, probe};

    #[gpui::test]
    fn the_badge_takes_its_fixed_height_and_hugs_its_text(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || Badge::new("Bundled").into_any_element());
        assert_eq!(height, Badge::HEIGHT);
        let short = laid_out_width(cx, || Badge::new("Local"));
        let long = laid_out_width(cx, || Badge::new("Installed from a file"));
        assert!(short < long && long < 680.0);
    }

    #[gpui::test]
    fn each_tone_tints_the_badge_in_its_own_colour(cx: &mut TestAppContext) {
        for tone in [Tone::Neutral, Tone::Accent, Tone::Error] {
            let (_, cx) = probe(cx, move || {
                Badge::new("Bundled").tone(tone).into_any_element()
            });
            let palette = cx.update(|_, cx| theme::palette(cx));
            let (_, tint) = tone.colours(&palette);
            assert!(paints_background(cx, tint), "{tone:?}");
        }
    }
}
