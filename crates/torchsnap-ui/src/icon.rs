// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Icon`: a Heroicon by name, an emoji or a decoded image, centred in a
//! square box of a fixed size.
//!
//! Images arrive decoded at the drawn pixel size, since GPUI's own image
//! caches never evict (architecture 5.7); `Icon` never decodes.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ImageSource, IntoElement, ParentElement, RenderImage, RenderOnce,
    SharedString, Styled, Window, div, img, px, svg,
};

use crate::assets::{FALLBACK_ICON_PATH, HeroIconAssets, hero_icon_path};
use crate::theme;

/// The theme colour a Heroicon is drawn in. Emoji and images keep their
/// own colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconTone {
    Primary,
    #[default]
    Secondary,
    Muted,
    Accent,
}

#[derive(Clone)]
enum IconSource {
    Hero(SharedString),
    Emoji(SharedString),
    Image(Arc<RenderImage>),
}

#[derive(IntoElement)]
pub struct Icon {
    source: IconSource,
    size: f32,
    tone: IconTone,
}

impl Icon {
    /// The side of the box unless [`Icon::size`] sets another.
    pub const DEFAULT_SIZE: f32 = 20.0;

    /// A Heroicon by name, or the fallback icon for a name the set lacks.
    pub fn hero(assets: &HeroIconAssets, name: &str) -> Self {
        Self::new(IconSource::Hero(hero_icon_path(assets, name)))
    }

    /// The icon of something that has none.
    pub fn fallback() -> Self {
        Self::new(IconSource::Hero(FALLBACK_ICON_PATH.into())).tone(IconTone::Muted)
    }

    pub fn emoji(emoji: impl Into<SharedString>) -> Self {
        Self::new(IconSource::Emoji(emoji.into()))
    }

    /// An image decoded at the drawn size.
    pub fn image(image: Arc<RenderImage>) -> Self {
        Self::new(IconSource::Image(image))
    }

    fn new(source: IconSource) -> Self {
        Self {
            source,
            size: Self::DEFAULT_SIZE,
            tone: IconTone::default(),
        }
    }

    /// The side of the square box in points.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub fn tone(mut self, tone: IconTone) -> Self {
        self.tone = tone;
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let color = match self.tone {
            IconTone::Primary => palette.text_primary,
            IconTone::Secondary => palette.text_secondary,
            IconTone::Muted => palette.text_muted,
            IconTone::Accent => palette.accent,
        };
        let inner: AnyElement = match self.source {
            IconSource::Hero(path) => svg()
                .path(path)
                .size(px(self.size))
                .text_color(color)
                .into_any_element(),
            // Emoji glyphs carry space above and below; at 80 % of the box
            // they fill it like the outline icons do.
            IconSource::Emoji(emoji) => div()
                .text_size(px(self.size * 0.8))
                .line_height(px(self.size))
                .child(emoji)
                .into_any_element(),
            IconSource::Image(image) => img(ImageSource::Render(image))
                .size(px(self.size))
                .into_any_element(),
        };
        div()
            .size(px(self.size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(inner)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::test_support::laid_out_height;

    fn decoded_square(side: u32) -> Arc<RenderImage> {
        let pixels = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 30, 30, 255]));
        Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
    }

    #[gpui::test]
    fn every_source_fills_a_box_of_its_size(cx: &mut TestAppContext) {
        let builders: [fn() -> Icon; 4] = [
            || Icon::hero(&HeroIconAssets::new(), "power"),
            Icon::fallback,
            || Icon::emoji("🧮"),
            // A favicon or an app icon: decoded by the caller at the drawn
            // size.
            || Icon::image(decoded_square(40)),
        ];
        for build in builders {
            let height = laid_out_height(cx, move || build().into_any_element());
            assert_eq!(height, Icon::DEFAULT_SIZE);
            let height = laid_out_height(cx, move || build().size(36.).into_any_element());
            assert_eq!(height, 36.0);
        }
    }

    #[test]
    fn an_unknown_name_shows_the_fallback() {
        let icon = Icon::hero(&HeroIconAssets::new(), "no-such-icon");
        let IconSource::Hero(path) = icon.source else {
            panic!("a hero icon");
        };
        assert_eq!(path.as_ref(), FALLBACK_ICON_PATH);
    }
}
