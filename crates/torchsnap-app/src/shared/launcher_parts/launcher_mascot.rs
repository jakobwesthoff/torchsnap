// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snappy over the card (`src/launcher/LauncherMascot.tsx` at `548d921b`): the decoded image in the
//! box `mascot::place` computed, relative to the card's top left corner.
//! The parent must be positioned at the card's corner. A double click on
//! an opaque pixel of the image calls `on_info`, the way to the info
//! overlay; it is not offered anywhere else. A click on a transparent
//! pixel passes through, as if the mascot were not there. The image is named by the variant's alt text, so
//! assistive technology reaches that text without the double click.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, ImageSource, MouseButton, Pixels, Point, RenderImage, SharedString, Window,
    canvas, div, img, prelude::*, px,
};
use torchsnap_ui::a11y::{Accessible, Role};

use super::mascot::MascotPlacement;

type InfoHandler = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LauncherMascot {
    image: Arc<RenderImage>,
    placement: MascotPlacement,
    alt: SharedString,
    on_info: InfoHandler,
}

/// The node of the mascot. An empty alt text leaves the image out of the
/// tree, as a nameless image would only be noise to a reader.
fn accessible(alt: &str) -> Accessible {
    if alt.is_empty() {
        Accessible::new(Role::Image).hidden()
    } else {
        Accessible::labelled(Role::Image, alt.to_owned())
    }
}

/// The lowest alpha (of 255) that counts as part of the figure. The
/// export's edges are anti-aliased, so the faint outermost pixels carry
/// alpha of a few units and are not worth a click; 16 leaves out those
/// fringes and nothing a person can see as the mascot.
const MIN_VISIBLE_ALPHA: u8 = 16;

/// Whether the frame's pixel under `position` is visible. The frame fills
/// `bounds` whatever its pixel size, so the position scales into it. A
/// position outside the box, or a frame without bytes, is not visible.
fn is_visible_at(image: &RenderImage, bounds: Bounds<Pixels>, position: Point<Pixels>) -> bool {
    let Some(bytes) = image.as_bytes(0) else {
        return false;
    };
    let size = image.size(0);
    let (width, height) = (size.width.0 as usize, size.height.0 as usize);
    let relative = position - bounds.origin;
    let (fx, fy) = (
        relative.x / bounds.size.width,
        relative.y / bounds.size.height,
    );
    if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
        return false;
    }
    let (column, row) = ((fx * width as f32) as usize, (fy * height as f32) as usize);
    // The pixels are BGRA, so the alpha is the fourth byte.
    bytes
        .get((row * width + column) * 4 + 3)
        .is_some_and(|&alpha| alpha >= MIN_VISIBLE_ALPHA)
}

impl LauncherMascot {
    pub fn new(
        image: Arc<RenderImage>,
        placement: MascotPlacement,
        alt: impl Into<SharedString>,
        on_info: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            image,
            placement,
            alt: alt.into(),
            on_info: Box::new(on_info),
        }
    }
}

impl RenderOnce for LauncherMascot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on_info = self.on_info;
        // The mouse handler cannot ask the element for its bounds, so a
        // canvas child hands them over while the frame is laid out.
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let recorded = bounds.clone();
        let image = self.image.clone();
        let node = accessible(&self.alt);
        node.apply(div().id("launcher-mascot"))
            .absolute()
            .left(px(self.placement.left))
            .top(px(self.placement.top))
            .size(px(self.placement.size))
            // Clicks on the figure stop here, so they never reach a
            // click-outside handler behind it. Clicks on transparent pixels
            // are left alone and reach whatever lies behind.
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if !is_visible_at(&image, bounds.get(), event.position) {
                    return;
                }
                cx.stop_propagation();
                if event.click_count >= 2 {
                    on_info(window, cx);
                }
            })
            .child(img(ImageSource::Render(self.image)).size_full())
            .child(
                canvas(
                    move |box_bounds, _, _| recorded.set(box_bounds),
                    |_, (), _, _| {},
                )
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full(),
            )
    }
}

#[cfg(test)]
#[path = "launcher_mascot_tests.rs"]
mod tests;
