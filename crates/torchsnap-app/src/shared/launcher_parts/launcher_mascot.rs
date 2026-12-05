// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snappy over the card (`LauncherMascot.tsx`): the decoded image in the
//! box `mascot::place` computed, relative to the card's top left corner.
//! The parent must be positioned at the card's corner.

use std::sync::Arc;

use gpui::{App, ImageSource, MouseButton, RenderImage, Window, div, img, prelude::*, px};

use super::mascot::MascotPlacement;

#[derive(IntoElement)]
pub struct LauncherMascot {
    image: Arc<RenderImage>,
    placement: MascotPlacement,
}

impl LauncherMascot {
    pub fn new(image: Arc<RenderImage>, placement: MascotPlacement) -> Self {
        Self { image, placement }
    }
}

impl RenderOnce for LauncherMascot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .absolute()
            .left(px(self.placement.left))
            .top(px(self.placement.top))
            .size(px(self.placement.size))
            // Clicks on the mascot stop here, so they never reach a
            // click-outside handler behind it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(img(ImageSource::Render(self.image)).size_full())
    }
}
