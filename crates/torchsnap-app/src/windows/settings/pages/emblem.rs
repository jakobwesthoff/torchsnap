// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Snappy emblem at the version line of the General page. It is the
//! link to torchsnap.app: on hover and on keyboard focus the owl rises a
//! little and the address shows beside it.
//!
//! The emblem is drawn as a picture because GPUI's `svg()` has one tone and
//! the emblem has many. The picture is rasterised at the window's pixel
//! size off the main thread, and in the dark appearance a pale rim is
//! drawn round the owl, since its near black outline vanishes on the dark
//! surface.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, FocusHandle, Hsla, ImageFormat, ImageSource, InteractiveElement as _,
    ParentElement as _, Render, RenderImage, Rgba, StatefulInteractiveElement as _, Styled as _,
    Window, div, img, px,
};
use image::RgbaImage;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::focus_ring::{Placement, focus_ring};
use torchsnap_ui::image::{
    ImageCache, ImageKey, ImageState, decode_trusted_square, render_image_from_rgba,
    rgba_from_render_image,
};
use torchsnap_ui::motion::{Curve, Tween};
use torchsnap_ui::released::ignore_released;
use torchsnap_ui::theme::{self, Theme};

use crate::models::opener_jobs::OpenerJobs;
use crate::tokens::AppColors;

/// What the emblem opens.
pub const WEBSITE: &str = "https://torchsnap.app/";

/// The address shown beside the lifted emblem, and the link's name.
const ADDRESS: &str = "torchsnap.app";

/// What assistive technology reads after the name.
const DESCRIPTION: &str = "Opens the Torchsnap website in your browser";

const SOURCE: &[u8] = include_bytes!("../../../../../../assets/snappy-emblem-feathered.svg");

// =========================================================
// Geometry
// =========================================================

// The emblem file is a 1024 px square with the owl inside. The page shows
// a window onto it, from a little above the ears down to a cut at the
// beak, the framing of the Tauri build's `rising` emblem and the app icon.
// Whatever lies outside the window is clipped, so the owl rises out of its
// frame and the cut stays on the bottom edge.

/// The side of the emblem file.
const SOURCE_SIDE: f32 = 1024.;
/// The box the owl fills in the emblem file: left, top, width, height.
const OWL: (f32, f32, f32, f32) = (18., 55., 988., 892.);
/// The owl's share of the width of the app icon's tile, which the framing
/// keeps so the owl looks the same here and there.
const OWL_SHARE_OF_WIDTH: f32 = 780. / 824.;
/// Where the bottom edge cuts the owl, as a share of its height.
const CUT_AT: f32 = 0.74;
/// The room above the ears, as a share of the owl's height.
const HEADROOM: f32 = 0.12;
/// How far the owl rises, as a share of its height. Its ears stay inside
/// `HEADROOM`, overshoot included.
const LIFT: f32 = 0.05;
/// The width of the emblem on the page, in points.
const EMBLEM_WIDTH: f32 = 96.;

/// Empty room between the link's bounds and the picture. The focus ring
/// stands off the picture by its usual reach, so it lies this much less
/// beyond the link.
const FOCUS_PADDING: f32 = 2.;
/// The corner radius of the link's bounds.
const FOCUS_RADIUS: f32 = 6.;
/// Space between the address and the emblem.
const ADDRESS_GAP: f32 = 16.;
const ADDRESS_TEXT_SIZE: f32 = 12.;

/// The window onto the emblem file: left, top, width, height.
fn frame() -> (f32, f32, f32, f32) {
    let margin = (OWL.2 / OWL_SHARE_OF_WIDTH - OWL.2) / 2.;
    (
        OWL.0 - margin,
        OWL.1 - HEADROOM * OWL.3,
        OWL.2 + 2. * margin,
        (HEADROOM + CUT_AT) * OWL.3,
    )
}

/// Points per pixel of the emblem file.
fn scale() -> f32 {
    EMBLEM_WIDTH / frame().2
}

/// The height of the visible emblem, in points.
fn box_height() -> f32 {
    frame().3 * scale()
}

/// How far the owl rises, in points.
pub(super) fn lift_points() -> f32 {
    LIFT * OWL.3 * scale()
}

/// The height of the picture in the box: the visible emblem and the owl's
/// rise below it, in points.
fn picture_height() -> f32 {
    box_height() + lift_points()
}

/// The side of the picture to rasterise, in pixels: the whole emblem file
/// at the size it is drawn, on a screen with `scale_factor` pixels per
/// point.
fn raster_side(scale_factor: f32) -> u32 {
    (SOURCE_SIDE * scale() * scale_factor).ceil() as u32
}

// =========================================================
// Motion
// =========================================================

/// The owl rises with an overshoot, as the Tauri build's
/// `cubic-bezier(0.34, 1.56, 0.64, 1)`.
const RISE: (Duration, Curve) = (
    Duration::from_millis(180),
    Curve::CubicBezier(0.34, 1.56, 0.64, 1.0),
);
/// It settles back in CSS `ease-out`.
const SETTLE: (Duration, Curve) = (
    Duration::from_millis(260),
    Curve::CubicBezier(0.0, 0.0, 0.58, 1.0),
);

// =========================================================
// The picture
// =========================================================

/// The width of the rim's blur, in points.
const RIM_BLUR: f32 = 0.75;

/// `image` with a rim of `rim` round its opaque parts: the picture's alpha
/// tinted in `rim` and blurred by `sigma` pixels, with the picture drawn
/// over it.
fn with_rim(image: RgbaImage, rim: Hsla, sigma: f32) -> RgbaImage {
    let tint = Rgba::from(rim);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut halo = image.clone();
    for pixel in halo.pixels_mut() {
        pixel.0 = [
            channel(tint.r),
            channel(tint.g),
            channel(tint.b),
            channel(f32::from(pixel.0[3]) / 255.0 * tint.a),
        ];
    }
    let mut halo = image::imageops::blur(&halo, sigma);
    image::imageops::overlay(&mut halo, &image, 0, 0);
    halo
}

/// The window onto `image`, which is the emblem file `side` pixels square:
/// the frame and the room the owl rises into below it. The frame reaches
/// past the file's left edge, which stays transparent.
fn crop_to_frame(image: &RgbaImage, side: u32) -> RgbaImage {
    let pixels = side as f32 / SOURCE_SIDE;
    let (x, y, width, height) = frame();
    let size = |points: f32| (points * pixels).round() as u32;
    let mut window = RgbaImage::new(size(width), size(height + LIFT * OWL.3));
    image::imageops::overlay(
        &mut window,
        image,
        -((x * pixels).round() as i64),
        -((y * pixels).round() as i64),
    );
    window
}

/// The emblem as a picture of the frame and the owl's rise, drawn from the
/// file `side` pixels square, with the rim of `rim` when it is visible.
/// Runs on a background thread.
fn rasterise(rim: Hsla, side: u32, scale_factor: f32) -> Option<RenderImage> {
    let rendered = decode_trusted_square(ImageFormat::Svg, SOURCE, side)?;
    let rgba = rgba_from_render_image(&rendered)?;
    let rgba = if rim.a > 0.0 {
        with_rim(rgba, rim, RIM_BLUR * scale_factor)
    } else {
        rgba
    };
    Some(render_image_from_rgba(crop_to_frame(&rgba, side)))
}

type Rasteriser = fn(Hsla, u32, f32) -> Option<RenderImage>;

/// What the cache keys a picture by besides its size: the rim, which is
/// what differs between the appearances.
fn rim_key(rim: Hsla) -> u32 {
    let rgba = Rgba::from(rim);
    [rgba.r, rgba.g, rgba.b, rgba.a]
        .into_iter()
        .fold(0, |packed, value| {
            (packed << 8) | u32::from((value.clamp(0.0, 1.0) * 255.0).round() as u8)
        })
}

// =========================================================
// The view
// =========================================================

/// What assistive technology gets of the link: the picture and the address
/// are not nodes of their own.
fn link_accessible() -> Accessible {
    Accessible::labelled(Role::Link, ADDRESS).described(DESCRIPTION)
}

pub struct EmblemLink {
    opener: OpenerJobs,
    rasterise: Rasteriser,
    focus: FocusHandle,
    hovered: bool,
    /// How far the owl has risen, from 0 to 1.
    rise: Tween,
    /// Pictures by rim and size. It keeps one: a result for a size or
    /// appearance the window has left is dropped, and a picture that is
    /// replaced goes from the window's atlas.
    pictures: ImageCache<u32>,
    wanted: Option<ImageKey<u32>>,
    /// The picture drawn: the last one that was ready, so a change of
    /// appearance or screen does not blank the emblem while the next one
    /// is made.
    shown: Option<Arc<RenderImage>>,
}

impl EmblemLink {
    pub fn new(opener: OpenerJobs, cx: &mut Context<Self>) -> Self {
        Self::with_rasteriser(opener, rasterise, cx)
    }

    fn with_rasteriser(opener: OpenerJobs, rasterise: Rasteriser, cx: &mut Context<Self>) -> Self {
        // The window's atlas drops a closed window's pictures itself; the
        // release only has to forget the one that is shown.
        cx.on_release(|this, cx| {
            if let Some(shown) = this.shown.take() {
                cx.drop_image(shown, None);
            }
        })
        .detach();
        Self {
            opener,
            rasterise,
            focus: cx.focus_handle().tab_stop(true),
            hovered: false,
            rise: Tween::new(0.0),
            pictures: ImageCache::new(1),
            wanted: None,
            shown: None,
        }
    }

    /// The handle a test follows through the tab order.
    #[cfg(test)]
    pub(super) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    fn open_website(&self, cx: &gpui::App) {
        self.opener.open_url(WEBSITE, cx).detach();
    }

    /// Whether the owl is up: under the pointer, or focused from the
    /// keyboard. A click focuses the link without lifting it, until a key
    /// is pressed, which is how GPUI shows the focus ring as well.
    fn lifted(&self, window: &Window) -> bool {
        self.hovered || (self.focus.is_focused(window) && window.last_input_was_keyboard())
    }

    /// Starts the move toward the lifted or the resting position, and
    /// returns how far the owl has risen at the frame being drawn. Under
    /// Reduce motion the owl stays down: a jump is motion too.
    fn rise_now(&mut self, lifted: bool, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let reduce_motion = Theme::of(cx).reduce_motion;
        let (to, (duration, curve)) = if lifted && !reduce_motion {
            (1.0, RISE)
        } else {
            (0.0, SETTLE)
        };
        self.rise.retarget_with(to, duration, curve);
        let progress = self.rise.sample(cx.background_executor().now());
        if self.rise.is_running() {
            window.request_animation_frame();
        }
        progress
    }

    /// Shows the picture for the window's pixel size and the theme's rim
    /// once it is ready, and starts making it if nobody did yet.
    fn ensure_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rim = AppColors::of(cx).emblem_rim;
        let scale_factor = window.scale_factor();
        let key = ImageKey::new(rim_key(rim), raster_side(scale_factor));
        match self.pictures.get(&key) {
            Some(ImageState::Ready(picture)) => {
                self.shown = Some(picture.clone());
                self.wanted = Some(key);
            }
            Some(ImageState::Loading | ImageState::Failed) => self.wanted = Some(key),
            None => {
                self.pictures.mark_loading(key.clone());
                self.wanted = Some(key.clone());
                let rasterise = self.rasterise;
                cx.spawn_in(window, async move |this, cx| {
                    let side = key.pixel_size;
                    let picture = cx
                        .background_spawn(async move {
                            rasterise(rim, side, scale_factor).map(Arc::new)
                        })
                        .await;
                    ignore_released(this.update_in(cx, |this, window, cx| {
                        this.pictures.finish(key.clone(), picture, window, cx);
                        // Replacing the picture that is shown in the same
                        // step as its eviction keeps a frame from drawing a
                        // texture the atlas just dropped.
                        if this.wanted.as_ref() == Some(&key)
                            && let Some(ImageState::Ready(picture)) = this.pictures.peek(&key)
                        {
                            this.shown = Some(picture.clone());
                        }
                        cx.notify();
                    }));
                })
                .detach();
            }
        }
    }
}

impl Render for EmblemLink {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let palette = theme::palette(cx);
        self.ensure_picture(window, cx);
        let lifted = self.lifted(window);
        let rise = self.rise_now(lifted, window, cx);

        let picture = self.shown.clone().map(|picture| {
            img(ImageSource::Render(picture))
                .absolute()
                .left(px(0.))
                .top(px(-rise * lift_points()))
                .w(px(EMBLEM_WIDTH))
                .h(px(picture_height()))
                .debug_selector(|| "general-emblem-image".to_owned())
        });
        let emblem = div()
            .relative()
            .flex_none()
            .w(px(EMBLEM_WIDTH))
            .h(px(box_height()))
            .overflow_hidden()
            .debug_selector(|| "general-emblem-box".to_owned())
            .children(picture);

        // The address is part of the link, so the pointer can move from the
        // emblem onto it without leaving, and a click on it opens the site.
        let address = lifted.then(|| {
            div()
                .debug_selector(|| "general-emblem-address".to_owned())
                .text_size(px(ADDRESS_TEXT_SIZE))
                .text_color(palette.text_tertiary)
                .child(ADDRESS)
        });

        let link = div()
            .id("general-emblem")
            .debug_selector(|| "general-emblem".to_owned())
            .flex()
            .items_center()
            .gap(px(ADDRESS_GAP))
            .p(px(FOCUS_PADDING))
            .rounded(px(FOCUS_RADIUS))
            .cursor_pointer()
            // The ring is concentric with the link's rounded corners, so the
            // corners it follows are the link's, inset by the padding.
            .child(focus_ring(
                &self.focus,
                FOCUS_RADIUS - FOCUS_PADDING,
                Placement::Outside {
                    inset: FOCUS_PADDING,
                },
                cx,
            ));
        link_accessible()
            .apply(link)
            .track_focus(&self.focus)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hovered = *hovered;
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, _, cx| this.open_website(cx)))
            .children(address)
            .child(emblem)
    }
}

#[cfg(test)]
mod tests;
