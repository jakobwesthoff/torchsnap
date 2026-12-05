// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window samples of the docs gallery: a picture of one of the app's
//! windows in two framings. The plain one is the window as the renderer
//! draws it, with the corners of a macOS window and nothing outside them.
//! The framed one adds what the system draws around such a window: its
//! edge, the shadow and the three window buttons.
//!
//! The Settings and Welcome windows open with a transparent title bar, so
//! their content runs under the bar and the buttons float on it, and the
//! system draws no title there (GPUI hides it, `gpui_macos` `window.rs`
//! `setTitleVisibility`). Their frame needs no bar. The Update and
//! Developer Tools windows have the system's standard bar with their title.
//! Their capture holds the content only, so [`with_title_bar`] stacks a
//! drawn bar on top of it before the frame goes round the whole.
//!
//! The numbers come from two screenshots of a real macOS window with a
//! standard title bar, the earlier Developer Tools window of this app,
//! `src/assets/screenshots/devtools-console-{light,dark}.png` of the
//! `torchsnap-docs` repository (2 pixels to a point): the window's corner
//! radius, the buttons' diameter, pitch, colours and their position in a
//! default title bar, the edge lines and the shadow of each appearance,
//! and the bar's height, colours, hairline and title position.
//! What the screenshots do not hold (the look of a disabled button, where
//! GPUI puts a button that it moves) is estimated, and says so below.

use std::path::Path;

use gpui::{
    App, AppContext as _, Context, FontWeight, HeadlessAppContext, IntoElement, ParentElement as _,
    Render, Styled as _, Window, WindowAppearance, WindowHandle, black, div, px, size, white,
};
use image::{Rgba, RgbaImage};
use torchsnap_ui::test_support::screenshot::{Scene, capture};

/// The test platform's scale: pixels to a point.
const SCALE: f32 = 2.0;

/// The window's corner radius in points: the arc of the screenshots' top
/// corners fits a radius of 34 pixels.
const CORNER_RADIUS: f32 = 17.0;

/// The diameter of a window button in points and the distance between the
/// centres of two: 28 pixels and 44 in the screenshots.
const BUTTON_DIAMETER: f32 = 14.0;
const BUTTON_PITCH: f32 = 22.0;

/// The width of the darker ring inside a button in the light appearance,
/// in pixels (the dark one has none).
const BUTTON_RING: f32 = 2.0;

/// Where AppKit puts the first button of a default title bar: the left
/// edge of the circle 13 points from the window's edge and its centre
/// 15.75 points from the top (the screenshots: 26 and 31.5 pixels).
const DEFAULT_LEFT: f32 = 13.0;
const DEFAULT_CENTRE_Y: f32 = 15.75;

/// The height of a standard title bar in points: the screenshots' bar runs
/// from the window's top edge to the hairline 64 pixels below it.
const TITLE_BAR_HEIGHT: f32 = 32.0;

/// How far the title's first letter lies from the window's left edge in
/// points: 170 pixels in the screenshots, 14 points after the zoom button.
/// The system sets the title of this window to the left, next to the
/// buttons, not in the middle of the bar.
const TITLE_LEFT: f32 = 85.0;

/// The size of the title in points. Estimated: the ascender-to-descender
/// extent of "Developer Tools" in the screenshots is 12 points, which is
/// what a 13 point face has.
const TITLE_SIZE: f32 = 13.0;

/// The room the frame leaves round the window for the shadow, in pixels.
/// The shadow is fainter than 1 % beyond it.
const MARGIN_SIDES: u32 = 100;
const MARGIN_TOP: u32 = 70;
const MARGIN_BOTTOM: u32 = 130;

/// Where the three window buttons are and whether the close button is
/// enabled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrafficLights {
    /// The left edge of the close button in points from the window's.
    left: f32,
    /// The centre line of the buttons in points from the window's top.
    centre_y: f32,
    close_enabled: bool,
}

impl TrafficLights {
    /// The buttons of a window that sets no position: where AppKit puts
    /// them.
    pub const fn standard() -> Self {
        Self {
            left: DEFAULT_LEFT,
            centre_y: DEFAULT_CENTRE_Y,
            close_enabled: true,
        }
    }

    /// The buttons of a window whose options give GPUI
    /// `traffic_light_position` `(x, y)`. GPUI puts the close button's
    /// frame at `x` from the left in a bar as high as the button plus `y`
    /// above and below, so the button's top edge lies `y` from the top.
    /// The button's frame is taken to be as large as its circle; AppKit's
    /// real frame is not known here.
    pub const fn placed_at(x: f32, y: f32) -> Self {
        Self {
            left: x,
            centre_y: y + BUTTON_DIAMETER / 2.0,
            close_enabled: true,
        }
    }

    /// The same buttons with the close button disabled, as a window that
    /// only closes through its own finish has it.
    #[must_use]
    pub const fn with_close_disabled(self) -> Self {
        Self {
            close_enabled: false,
            ..self
        }
    }
}

/// Writes `<name>-plain-<appearance>.png` and `<name>-framed-<appearance>.png`
/// for both appearances into `directory`, which it creates. `window`
/// renders the window's own picture in an appearance.
pub fn write_window_samples(
    directory: &Path,
    name: &str,
    lights: TrafficLights,
    window: impl Fn(WindowAppearance) -> RgbaImage,
) {
    std::fs::create_dir_all(directory).expect("the gallery directory can be created");
    for (appearance, suffix) in [
        (WindowAppearance::Light, "light"),
        (WindowAppearance::Dark, "dark"),
    ] {
        let picture = window(appearance);
        plain(&picture)
            .save(directory.join(format!("{name}-plain-{suffix}.png")))
            .expect("the PNG can be written");
        framed(&picture, appearance, lights)
            .save(directory.join(format!("{name}-framed-{suffix}.png")))
            .expect("the PNG can be written");
    }
}

/// Writes `<name>-light.png` and `<name>-dark.png` into `directory`, which
/// it creates: the window in a macOS frame, in both appearances.
pub fn write_framed_samples(
    directory: &Path,
    name: &str,
    lights: TrafficLights,
    window: impl Fn(WindowAppearance) -> RgbaImage,
) {
    std::fs::create_dir_all(directory).expect("the gallery directory can be created");
    for (appearance, suffix) in [
        (WindowAppearance::Light, "light"),
        (WindowAppearance::Dark, "dark"),
    ] {
        framed(&window(appearance), appearance, lights)
            .save(directory.join(format!("{name}-{suffix}.png")))
            .expect("the PNG can be written");
    }
}

// =========================================================
// Shapes
// =========================================================

/// The signed distance in pixels from `at` to the edge of a rounded
/// rectangle: negative inside.
fn rounded_rectangle_distance(
    at: (f32, f32),
    origin: (f32, f32),
    size: (f32, f32),
    radius: f32,
) -> f32 {
    let half = (size.0 / 2.0, size.1 / 2.0);
    let centre = (origin.0 + half.0, origin.1 + half.1);
    let q = (
        (at.0 - centre.0).abs() - (half.0 - radius),
        (at.1 - centre.1).abs() - (half.1 - radius),
    );
    q.0.max(0.0).hypot(q.1.max(0.0)) + q.0.max(q.1).min(0.0) - radius
}

/// How much of a pixel lies inside an edge `distance` pixels away from
/// its centre, as an antialiased edge needs it.
fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// `window` with the corners of a macOS window: whatever lies outside the
/// rounded outline is transparent, and the outline's edge is antialiased.
/// The colours of the pixels stay as they are.
pub fn plain(window: &RgbaImage) -> RgbaImage {
    let size = (window.width() as f32, window.height() as f32);
    let mut result = window.clone();
    for (x, y, pixel) in result.enumerate_pixels_mut() {
        let distance = rounded_rectangle_distance(
            (x as f32 + 0.5, y as f32 + 0.5),
            (0.0, 0.0),
            size,
            CORNER_RADIUS * SCALE,
        );
        pixel.0[3] = (f32::from(pixel.0[3]) * coverage(distance)).round() as u8;
    }
    result
}

// =========================================================
// The shadow
// =========================================================

/// How the system's shadow looks in an appearance, fitted to the
/// screenshots: the share of black at the window's edge on a side where
/// the shadow has no offset, the blur's standard deviation and the offset
/// downwards, the last two in pixels. The light screenshot's shadow is
/// fainter and tighter than the dark one's.
struct Shadow {
    strength: f32,
    sigma: f32,
    offset_y: f32,
}

impl Shadow {
    fn of(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                strength: 0.65,
                sigma: 42.0,
                offset_y: 36.0,
            },
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self {
                strength: 0.31,
                sigma: 24.0,
                offset_y: 12.0,
            },
        }
    }
}

/// The shadow's alpha for every pixel of a canvas of `size`, for a window
/// at `origin` of `window_size` pixels. The blur runs at half the
/// resolution, which a shadow this soft does not show.
fn shadow_alpha(
    size: (u32, u32),
    origin: (f32, f32),
    window_size: (f32, f32),
    shadow: Shadow,
) -> impl Fn(u32, u32) -> f32 {
    const DOWN: u32 = 2;
    let (width, height) = (size.0.div_ceil(DOWN), size.1.div_ceil(DOWN));
    let mut mask = vec![0.0_f32; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            let at = (
                (x as f32 + 0.5) * DOWN as f32,
                (y as f32 + 0.5) * DOWN as f32,
            );
            let distance = rounded_rectangle_distance(
                at,
                (origin.0, origin.1 + shadow.offset_y),
                window_size,
                CORNER_RADIUS * SCALE,
            );
            mask[(y * width + x) as usize] = coverage(distance);
        }
    }
    let sigma = shadow.sigma / DOWN as f32;
    let reach = (sigma * 3.0).ceil() as i32;
    let kernel: Vec<f32> = (-reach..=reach)
        .map(|offset| (-(offset * offset) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f32 = kernel.iter().sum();
    let blur = |source: &[f32], along_x: bool| {
        let mut result = vec![0.0_f32; source.len()];
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let mut sum = 0.0;
                for (index, weight) in kernel.iter().enumerate() {
                    let step = index as i32 - reach;
                    let (sx, sy) = if along_x {
                        (x + step, y)
                    } else {
                        (x, y + step)
                    };
                    if (0..width as i32).contains(&sx) && (0..height as i32).contains(&sy) {
                        sum += weight * source[(sy as u32 * width + sx as u32) as usize];
                    }
                }
                result[(y as u32 * width + x as u32) as usize] = sum / total;
            }
        }
        result
    };
    let blurred = blur(&blur(&mask, true), false);
    let strength = shadow.strength;
    move |x, y| {
        let at = (
            ((x as f32 + 0.5) / DOWN as f32 - 0.5).clamp(0.0, (width - 1) as f32),
            ((y as f32 + 0.5) / DOWN as f32 - 0.5).clamp(0.0, (height - 1) as f32),
        );
        let (x0, y0) = (at.0.floor() as u32, at.1.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
        let (fx, fy) = (at.0 - x0 as f32, at.1 - y0 as f32);
        let value = |x: u32, y: u32| blurred[(y * width + x) as usize];
        let top = value(x0, y0) * (1.0 - fx) + value(x1, y0) * fx;
        let bottom = value(x0, y1) * (1.0 - fx) + value(x1, y1) * fx;
        strength * (top * (1.0 - fy) + bottom * fy)
    }
}

// =========================================================
// The window buttons
// =========================================================

/// The colours of one button: its fill and, in the light appearance, the
/// darker ring inside its edge.
struct ButtonColours {
    fill: [f32; 3],
    ring: Option<[f32; 3]>,
}

/// The colours of the close, minimise and zoom buttons, measured from the
/// screenshots. The disabled close button is an estimate: the screenshots
/// show no disabled button, and this is the grey of an inactive one.
fn button_colours(appearance: WindowAppearance, index: usize, enabled: bool) -> ButtonColours {
    let dark = matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    if !enabled {
        return if dark {
            ButtonColours {
                fill: [74.0, 74.0, 76.0],
                ring: None,
            }
        } else {
            ButtonColours {
                fill: [208.0, 208.0, 208.0],
                ring: Some([190.0, 190.0, 190.0]),
            }
        };
    }
    let (fill, ring) = [
        ([255.0, 85.0, 77.0], [224.0, 75.0, 68.0]),
        ([255.0, 189.0, 45.0], [225.0, 166.0, 40.0]),
        ([41.0, 201.0, 63.0], [37.0, 176.0, 56.0]),
    ][index];
    ButtonColours {
        fill,
        ring: (!dark).then_some(ring),
    }
}

// =========================================================
// The title bar
// =========================================================

/// What the bar looks like in an appearance.
struct BarColours {
    /// The bar's background: white in the light appearance. In the dark
    /// one the screenshot's bar is tinted by the desktop behind the
    /// translucent bar, and this is its measured colour.
    background: [u8; 3],
    /// The line between the bar and the content, one pixel high.
    hairline: [u8; 3],
    /// The title's colour: the darkest (light) and the brightest (dark)
    /// pixel of the screenshots' title, 89 and (176, 171, 169). The strokes
    /// of the screenshots' face never reach the label colour itself, so
    /// the colour that draws the bar's title as dark and as bright is
    /// taken, and the title's weight is an estimate.
    title: [u8; 3],
}

impl BarColours {
    fn of(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                background: [52, 47, 45],
                hairline: [41, 41, 41],
                title: [176, 171, 169],
            },
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self {
                background: [255, 255, 255],
                hairline: [227, 227, 227],
                title: [89, 89, 89],
            },
        }
    }
}

/// The view the title's glyphs are drawn from: black on white, in the
/// system font so that a Mac draws them as the system would, at the title's
/// offset. The picture holds only how much of each pixel the glyphs cover.
/// The bar's measured colours are not GPUI's to paint, so
/// [`tint_title`] puts them in.
struct TitleGlyphs {
    title: String,
}

impl Render for TitleGlyphs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .pl(px(TITLE_LEFT))
            .bg(white())
            .font_family(".SystemUIFont")
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(TITLE_SIZE))
            .text_color(black())
            .child(self.title.clone())
    }
}

/// The title bar of `glyphs`, a picture of black glyphs on white: every
/// pixel is the bar's background where the glyphs leave it alone and the
/// title's colour where they cover it, and the share of coverage in
/// between at an antialiased edge.
fn tint_title(glyphs: &RgbaImage, appearance: WindowAppearance) -> RgbaImage {
    let colours = BarColours::of(appearance);
    let mut bar = RgbaImage::new(glyphs.width(), glyphs.height());
    for (x, y, glyph) in glyphs.enumerate_pixels() {
        let darkness = glyph.0[..3].iter().map(|&c| f32::from(c)).sum::<f32>() / 3.0;
        let coverage = 1.0 - darkness / 255.0;
        let mixed = |channel: usize| {
            let background = f32::from(colours.background[channel]);
            let title = f32::from(colours.title[channel]);
            (background + (title - background) * coverage).round() as u8
        };
        bar.put_pixel(x, y, Rgba([mixed(0), mixed(1), mixed(2), 255]));
    }
    bar
}

/// The picture of a title bar with `title`, `width` pixels wide.
pub fn title_bar(title: &str, width: u32, appearance: WindowAppearance) -> RgbaImage {
    let title = title.to_owned();
    let glyphs = capture(Scene::new(
        size(px(width as f32 / SCALE), px(TITLE_BAR_HEIGHT)),
        appearance,
        |_: &mut App| {},
        move |_: &mut Window, cx: &mut App| cx.new(|_| TitleGlyphs { title }),
        |_: &mut HeadlessAppContext, _: &WindowHandle<TitleGlyphs>| {},
    ));
    tint_title(&glyphs, appearance)
}

/// `bar` above one pixel of hairline above `content`. The hairline is the
/// system's line between a title bar and the window below it.
pub fn stack_title_bar(
    bar: &RgbaImage,
    content: &RgbaImage,
    appearance: WindowAppearance,
) -> RgbaImage {
    assert_eq!(bar.width(), content.width(), "the bar spans the window");
    let hairline = BarColours::of(appearance).hairline;
    let mut stacked = RgbaImage::new(bar.width(), bar.height() + 1 + content.height());
    image::imageops::replace(&mut stacked, bar, 0, 0);
    for x in 0..bar.width() {
        stacked.put_pixel(
            x,
            bar.height(),
            Rgba([hairline[0], hairline[1], hairline[2], 255]),
        );
    }
    image::imageops::replace(&mut stacked, content, 0, i64::from(bar.height()) + 1);
    stacked
}

/// `content`, the capture of a window with a standard title bar, under the
/// bar the system draws for it, titled `title`.
pub fn with_title_bar(content: &RgbaImage, title: &str, appearance: WindowAppearance) -> RgbaImage {
    stack_title_bar(
        &title_bar(title, content.width(), appearance),
        content,
        appearance,
    )
}

// =========================================================
// The framed window
// =========================================================

/// Composites `colour` with `alpha` over the premultiplied `base`.
fn over(base: [f32; 4], colour: [f32; 3], alpha: f32) -> [f32; 4] {
    let keep = 1.0 - alpha;
    [
        colour[0] * alpha + base[0] * keep,
        colour[1] * alpha + base[1] * keep,
        colour[2] * alpha + base[2] * keep,
        alpha + base[3] * keep,
    ]
}

/// `window` as a macOS window on a transparent canvas: its rounded
/// corners, the system's edge lines, the shadow of `appearance` and the
/// buttons of `lights`.
pub fn framed(
    window: &RgbaImage,
    appearance: WindowAppearance,
    lights: TrafficLights,
) -> RgbaImage {
    let dark = matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let canvas = (
        window.width() + 2 * MARGIN_SIDES,
        window.height() + MARGIN_TOP + MARGIN_BOTTOM,
    );
    let origin = (MARGIN_SIDES as f32, MARGIN_TOP as f32);
    let window_size = (window.width() as f32, window.height() as f32);
    let radius = CORNER_RADIUS * SCALE;
    let shadow = shadow_alpha(canvas, origin, window_size, Shadow::of(appearance));

    // The edge the system draws: a line outside the window, and in the
    // dark appearance two lighter lines inside it.
    let outer_alpha = if dark { 0.94 } else { 0.25 };
    let button_radius = BUTTON_DIAMETER * SCALE / 2.0;
    let centres: Vec<(f32, f32)> = (0..3)
        .map(|index| {
            (
                origin.0
                    + (lights.left + BUTTON_DIAMETER / 2.0 + index as f32 * BUTTON_PITCH) * SCALE,
                origin.1 + lights.centre_y * SCALE,
            )
        })
        .collect();

    let mut result = RgbaImage::new(canvas.0, canvas.1);
    for (x, y, pixel) in result.enumerate_pixels_mut() {
        let at = (x as f32 + 0.5, y as f32 + 0.5);
        let mut colour = over([0.0; 4], [0.0; 3], shadow(x, y));

        let distance = rounded_rectangle_distance(at, origin, window_size, radius);
        // One pixel of black round the window.
        let outside_line = (distance + 0.5).clamp(0.0, 1.0) * (1.5 - distance).clamp(0.0, 1.0);
        colour = over(colour, [0.0; 3], outside_line * outer_alpha);

        let inside = coverage(distance);
        if inside > 0.0 {
            let local = (
                ((at.0 - origin.0) as i64).clamp(0, window.width() as i64 - 1) as u32,
                ((at.1 - origin.1) as i64).clamp(0, window.height() as i64 - 1) as u32,
            );
            let source = window.get_pixel(local.0, local.1).0;
            let mut surface = [
                f32::from(source[0]),
                f32::from(source[1]),
                f32::from(source[2]),
            ];
            if dark {
                // Two lines of white on the window's edge, the outer one
                // brighter.
                let depth = -distance;
                let rim = if depth < 1.0 {
                    0.36
                } else if depth < 2.0 {
                    0.28
                } else {
                    0.0
                };
                for channel in &mut surface {
                    *channel += (255.0 - *channel) * rim;
                }
            }
            colour = over(colour, surface, inside * f32::from(source[3]) / 255.0);
        }

        for (index, centre) in centres.iter().enumerate() {
            let from_centre = (at.0 - centre.0).hypot(at.1 - centre.1);
            let covered = (button_radius - from_centre + 0.5).clamp(0.0, 1.0);
            if covered <= 0.0 {
                continue;
            }
            let colours = button_colours(appearance, index, index != 0 || lights.close_enabled);
            let mut paint = colours.fill;
            if let Some(ring) = colours.ring {
                let into_ring = (from_centre - (button_radius - BUTTON_RING) + 0.5).clamp(0.0, 1.0);
                for channel in 0..3 {
                    paint[channel] += (ring[channel] - paint[channel]) * into_ring;
                }
            }
            colour = over(colour, paint, covered);
        }

        // Back from premultiplied.
        let alpha = colour[3];
        if alpha > 0.0 {
            *pixel = Rgba([
                (colour[0] / alpha).round().clamp(0.0, 255.0) as u8,
                (colour[1] / alpha).round().clamp(0.0, 255.0) as u8,
                (colour[2] / alpha).round().clamp(0.0, 255.0) as u8,
                (alpha * 255.0).round() as u8,
            ]);
        }
    }
    result
}

#[cfg(test)]
#[path = "docs_window_tests.rs"]
mod tests;
