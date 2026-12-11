// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Icon`: a Heroicon, an emoji or a decoded image, centred in a square
//! box of a fixed size.
//!
//! Images arrive decoded at the drawn pixel size, since GPUI's own image
//! caches never evict (architecture 5.7); `Icon` never decodes.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ImageSource, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderImage, RenderOnce, SharedString, Styled, Window, div, img, px, svg,
};

use crate::assets::{FALLBACK_ICON_PATH, HeroIconAssets, hero_icon_path};
use crate::primitive::style;
use crate::theme::{IconStep, Metrics, Theme};
use torchsnap_ui_kit::tokens::Color;

#[derive(Clone)]
enum IconSource {
    Hero(SharedString),
    Emoji(SharedString),
    Image(Arc<RenderImage>),
}

#[derive(IntoElement)]
pub struct Icon {
    source: IconSource,
    size: IconStep,
    color: Color,
    /// The colour a Heroicon takes while the pointer is on the ancestor
    /// that carries the named hover group.
    group_hover: Option<(SharedString, Color)>,
}

impl Icon {
    /// The colour of a Heroicon unless [`Icon::color`] sets another.
    pub const DEFAULT_COLOR: Color = Color::TextSecondary;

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
        Self::new(IconSource::Hero(FALLBACK_ICON_PATH.into())).color(Color::TextMuted)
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
            size: IconStep::default(),
            color: Self::DEFAULT_COLOR,
            group_hover: None,
        }
    }

    /// The step the side of the square box takes, `md` unless set.
    #[must_use]
    pub fn size(mut self, size: IconStep) -> Self {
        self.size = size;
        self
    }

    /// The colour of a Heroicon. Emoji and images keep their own.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

impl Icon {
    /// The colour of a Heroicon while the pointer is on the ancestor with
    /// the hover group `group`.
    pub(crate) fn group_hover_color(
        mut self,
        group: impl Into<SharedString>,
        color: Color,
    ) -> Self {
        self.group_hover = Some((group.into(), color));
        self
    }

    /// The side of the box.
    pub(crate) fn side(&self, metrics: &Metrics) -> Pixels {
        metrics.icon_step(self.size)
    }

    /// The font size of an emoji: 80 % of the box.
    fn emoji_font_size(&self, metrics: &Metrics) -> f32 {
        f32::from(self.side(metrics)) * 0.8
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let color = style::colour(self.color, &theme);
        let side = self.side(&theme.metrics);
        let emoji_font = self.emoji_font_size(&theme.metrics);
        let group_hover = self
            .group_hover
            .map(|(group, hover)| (group, style::colour(hover, &theme)));
        let inner: AnyElement = match self.source {
            // Tests find a drawn Heroicon by its asset path.
            IconSource::Hero(path) => {
                let icon = svg()
                    .path(path.clone())
                    .debug_selector(move || path.to_string())
                    .size(side)
                    .text_color(color);
                match group_hover {
                    Some((group, hover)) => icon
                        .group_hover(group, move |style| style.text_color(hover))
                        .into_any_element(),
                    None => icon.into_any_element(),
                }
            }
            // Emoji glyphs carry space above and below; at 80 % of the box
            // they fill it like the outline icons do.
            IconSource::Emoji(emoji) => div()
                .text_size(px(emoji_font))
                .line_height(side)
                .child(emoji)
                .into_any_element(),
            IconSource::Image(image) => img(ImageSource::Render(image))
                .size(side)
                .into_any_element(),
        };
        div()
            .size(side)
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
