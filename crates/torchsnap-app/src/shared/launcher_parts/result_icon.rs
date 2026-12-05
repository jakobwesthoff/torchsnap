// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The 36 px icon box at the start of a result row (`ResultRow.tsx`,
//! `EntryIconView`).

use std::sync::Arc;

use gpui::{
    AnyElement, App, ImageSource, RenderImage, SharedString, Window, div, img, prelude::*, px, svg,
};

use torchsnap_ui::assets::FALLBACK_ICON_PATH;
use torchsnap_ui::theme;

#[derive(IntoElement)]
pub struct ResultIcon {
    kind: IconKind,
}

enum IconKind {
    Hero(SharedString),
    Fallback,
    Emoji(SharedString),
    Image(Arc<RenderImage>),
    Pending,
}

impl ResultIcon {
    /// The box's side.
    pub const SIZE: f32 = 36.0;

    /// A hero icon by asset path, in the secondary text colour.
    pub fn hero(path: impl Into<SharedString>) -> Self {
        Self {
            kind: IconKind::Hero(path.into()),
        }
    }

    /// The fallback icon, muted.
    pub fn fallback() -> Self {
        Self {
            kind: IconKind::Fallback,
        }
    }

    pub fn emoji(emoji: impl Into<SharedString>) -> Self {
        Self {
            kind: IconKind::Emoji(emoji.into()),
        }
    }

    /// A decoded image, drawn at the box's size.
    pub fn image(image: Arc<RenderImage>) -> Self {
        Self {
            kind: IconKind::Image(image),
        }
    }

    /// An empty box while the image is decoded.
    pub fn pending() -> Self {
        Self {
            kind: IconKind::Pending,
        }
    }
}

impl RenderOnce for ResultIcon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let hero = |path: SharedString, color| {
            svg()
                .path(path)
                .size(px(28.))
                .text_color(color)
                .into_any_element()
        };
        let inner: AnyElement = match self.kind {
            IconKind::Hero(path) => hero(path, palette.text_secondary),
            IconKind::Fallback => hero(FALLBACK_ICON_PATH.into(), palette.text_muted),
            IconKind::Emoji(emoji) => div()
                .text_size(px(24.))
                .line_height(px(24.))
                .child(emoji)
                .into_any_element(),
            IconKind::Image(image) => img(ImageSource::Render(image))
                .size(px(Self::SIZE))
                .into_any_element(),
            IconKind::Pending => div().into_any_element(),
        };
        div()
            .size(px(Self::SIZE))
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
    use torchsnap_ui::test_support::laid_out_height;

    #[gpui::test]
    fn every_kind_fills_the_same_box(cx: &mut TestAppContext) {
        let builders: [fn() -> ResultIcon; 4] = [
            || ResultIcon::hero("heroicons/power.svg"),
            ResultIcon::fallback,
            || ResultIcon::emoji("🧮"),
            ResultIcon::pending,
        ];
        for build in builders {
            let height = laid_out_height(cx, move || build().into_any_element());
            assert_eq!(height, ResultIcon::SIZE);
        }
    }
}
