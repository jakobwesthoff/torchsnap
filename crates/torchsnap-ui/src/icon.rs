// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Icon`: a Heroicon, an emoji or a decoded image, centred in a square
//! box of a fixed size, or an empty box of that size while the image
//! loads.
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
    /// An empty box, while the image is decoded.
    Pending,
}

#[derive(IntoElement)]
pub struct Icon {
    source: IconSource,
    size: f32,
    /// The side of a Heroicon inside the box, the box's own by default.
    glyph: Option<f32>,
    /// The font size of an emoji, 80 % of the box by default.
    emoji_size: Option<f32>,
    tone: IconTone,
}

impl Icon {
    /// The side of the box unless [`Icon::size`] sets another.
    pub const DEFAULT_SIZE: f32 = 20.0;
    /// The side of the box at the start of a list row, see
    /// [`Icon::list_box`].
    pub const LIST_SIZE: f32 = 36.0;

    /// A Heroicon by name, or the fallback icon for a name the set lacks.
    pub fn hero(assets: &HeroIconAssets, name: &str) -> Self {
        Self::new(IconSource::Hero(hero_icon_path(assets, name)))
    }

    /// A Heroicon by the asset path of its file.
    pub fn hero_path(path: impl Into<SharedString>) -> Self {
        Self::new(IconSource::Hero(path.into()))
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

    /// An empty box of the icon's size, while the image is decoded.
    pub fn pending() -> Self {
        Self::new(IconSource::Pending)
    }

    fn new(source: IconSource) -> Self {
        Self {
            source,
            size: Self::DEFAULT_SIZE,
            glyph: None,
            emoji_size: None,
            tone: IconTone::default(),
        }
    }

    /// The side of the square box in points.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The box of a list row's icon: [`Icon::LIST_SIZE`] wide, a Heroicon
    /// of 28 and an emoji of 24 inside it.
    #[must_use]
    pub fn list_box(mut self) -> Self {
        self.size = Self::LIST_SIZE;
        self.glyph = Some(28.0);
        self.emoji_size = Some(24.0);
        self
    }

    #[must_use]
    pub fn tone(mut self, tone: IconTone) -> Self {
        self.tone = tone;
        self
    }
}

impl Icon {
    /// The font size of an emoji: the box's 80 % unless `list_box` fixed it.
    fn emoji_font_size(&self) -> f32 {
        self.emoji_size.unwrap_or(self.size * 0.8)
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
        let emoji_font = self.emoji_font_size();
        let inner: AnyElement = match self.source {
            IconSource::Hero(path) => svg()
                .path(path)
                .size(px(self.glyph.unwrap_or(self.size)))
                .text_color(color)
                .into_any_element(),
            // Emoji glyphs carry space above and below; at 80 % of the box
            // they fill it like the outline icons do.
            IconSource::Emoji(emoji) => div()
                .text_size(px(emoji_font))
                .line_height(px(self.emoji_size.unwrap_or(self.size)))
                .child(emoji)
                .into_any_element(),
            IconSource::Image(image) => img(ImageSource::Render(image))
                .size(px(self.size))
                .into_any_element(),
            IconSource::Pending => div().into_any_element(),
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
#[path = "icon_tests.rs"]
mod tests;
