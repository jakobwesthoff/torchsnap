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

use std::future::Future;
use std::sync::Arc;

use gpui::{
    AnimationExt as _, App, Asset, Context, FocusHandle, Hsla, ImageFormat, ImageSource,
    InteractiveElement as _, ParentElement as _, Render, RenderImage, Rgba, SpringAnimation,
    SpringConfig, StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};
use image::RgbaImage;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::focus_ring::{Placement, focus_ring};
use torchsnap_ui::image::{decode_trusted_square, render_image_from_rgba, rgba_from_render_image};
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui::theme::{self, Theme};
use torchsnap_ui_kit::tokens::TextSize;

use crate::services::opener_jobs::OpenerJobs;
use crate::windows::tokens::AppColors;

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
// beak, the framing of the app icon.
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
/// Space between the address and the emblem.
const ADDRESS_GAP: f32 = 16.;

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
pub(in crate::windows::settings) fn lift_points() -> f32 {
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

/// The owl rises past its lift by about a tenth, peaking near 100 ms.
const RISE: SpringConfig = SpringConfig::new(1568.0, 48.2, 1.0);
/// It settles back without going below its resting place, within 1 % after
/// 260 ms.
const SETTLE: SpringConfig = SpringConfig::new(625.0, 50.0, 1.0);
/// How close to its target, as a share of the lift, the spring counts as
/// arrived. GPUI's default, named so the tests wait for the same bound.
const SPRING_EPSILON: f32 = 0.001;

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

/// What makes one picture of the emblem: the rim, the side in pixels and
/// the screen's scale, which only the blur of the rim reads. The rim and
/// the scale hash and compare by their bits, as floats have no `Hash`, and
/// the rasteriser gets back exactly the values it was asked for. The
/// rasteriser is part of the key, so a test that hands in its own gets
/// pictures of its own.
#[derive(Clone)]
struct PictureKey {
    rim: Hsla,
    side: u32,
    scale_factor: u32,
    rasterise: Rasteriser,
}

impl PictureKey {
    fn rim_bits(&self) -> [u32; 4] {
        [self.rim.h, self.rim.s, self.rim.l, self.rim.a].map(f32::to_bits)
    }
}

impl std::hash::Hash for PictureKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.rim_bits().hash(state);
        self.side.hash(state);
        self.scale_factor.hash(state);
        self.rasterise.hash(state);
    }
}

impl PictureKey {
    fn new(rim: Hsla, side: u32, scale_factor: f32, rasterise: Rasteriser) -> Self {
        Self {
            rim,
            side,
            scale_factor: scale_factor.to_bits(),
            rasterise,
        }
    }
}

/// The emblem as a picture for one [`PictureKey`], made once for the whole
/// app on a background thread and shared by every settings window. `None`
/// is a picture that could not be made, which is kept as well so a frame
/// does not try again. GPUI keeps what it loaded for the life of the
/// process: a handful of pictures, one per appearance and screen scale.
enum EmblemPicture {}

impl Asset for EmblemPicture {
    type Source = PictureKey;
    type Output = Option<Arc<RenderImage>>;

    fn load(key: PictureKey, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        make_picture(key)
    }
}

async fn make_picture(key: PictureKey) -> Option<Arc<RenderImage>> {
    (key.rasterise)(key.rim, key.side, f32::from_bits(key.scale_factor)).map(Arc::new)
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
        Self {
            opener,
            rasterise,
            focus: cx.focus_handle().tab_stop(true),
            hovered: false,
            shown: None,
        }
    }

    /// The handle a test follows through the tab order.
    #[cfg(test)]
    pub(in crate::windows::settings) fn focus_handle(&self) -> &FocusHandle {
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

    /// Shows the picture for the window's pixel size and the theme's rim
    /// once it is ready. Until then the last one stays, so a change of
    /// appearance or screen does not blank the emblem while the next one is
    /// made.
    fn ensure_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scale_factor = window.scale_factor();
        let key = PictureKey::new(
            AppColors::of(cx).emblem_rim,
            raster_side(scale_factor),
            scale_factor,
            self.rasterise,
        );
        if let Some(picture) = window.use_asset::<EmblemPicture>(&key, cx).flatten() {
            self.shown = Some(picture);
        }
    }
}

impl Render for EmblemLink {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let palette = theme::palette(cx);
        self.ensure_picture(window, cx);
        let lifted = self.lifted(window);
        // Under Reduce motion the owl stays down: a jump is motion too.
        let rising = lifted && !Theme::of(cx).reduce_motion;

        let picture = self.shown.clone().map(|picture| {
            img(ImageSource::Render(picture))
                .absolute()
                .left(px(0.))
                .w(px(EMBLEM_WIDTH))
                .h(px(picture_height()))
                .debug_selector(|| "general-emblem-image".to_owned())
                .with_spring(
                    "general-emblem-rise",
                    SpringAnimation::new(if rising { RISE } else { SETTLE })
                        .to(rising)
                        .with_epsilon(SPRING_EPSILON),
                    |picture, phase| picture.top(px(-phase.0 * lift_points())),
                )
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
                .text_scale_size(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.text_muted)
                .child(ADDRESS)
        });

        // The corner radius of the link's bounds.
        let focus_radius = torchsnap_ui::theme::metrics(cx).radius_md;
        let link = div()
            .id("general-emblem")
            .debug_selector(|| "general-emblem".to_owned())
            .flex()
            .items_center()
            .gap(px(ADDRESS_GAP))
            .p(px(FOCUS_PADDING))
            .rounded(focus_radius)
            .cursor_pointer()
            // The ring is concentric with the link's rounded corners, so the
            // corners it follows are the link's, inset by the padding.
            .child(focus_ring(
                &self.focus,
                f32::from(focus_radius) - FOCUS_PADDING,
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
