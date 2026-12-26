// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fills the snow between two edges with colour, as a picture.
//!
//! Lengths are points from the card's top left corner, y down.

use image::{Rgba, RgbaImage};

use super::figure::Figure;
use super::noise::Noise;
use super::profile::{Cap, CardSnow, Edges, FeetSnow, smoothstep};

type Rgb = [f32; 3];

const WHITE: Rgb = [255.0; 3];
/// The snow's colour halfway down and at its foot.
const PALE: Rgb = [242.0, 247.0, 253.0];
const FOOT: Rgb = [200.0, 217.0, 238.0];
const HOLLOW: Rgb = [120.0, 156.0, 204.0];
const FIGURE_SHADE: Rgb = [86.0, 120.0, 170.0];
const OUTLINE: Rgb = [112.0, 144.0, 188.0];
const SHADOW: Rgb = [12.0, 28.0, 56.0];

/// The room around the snow for its shadow.
const MARGIN: f32 = 6.0;
/// How far below the card's upper edge any snow reaches.
const DEEPEST: f32 = 18.0;

/// A picture and where it goes.
pub struct Picture {
    pub area: Area,
    pub pixels: RgbaImage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// The snow on the card's edge, which lies behind the figure.
pub fn card_picture(snow: &CardSnow, scale: f32) -> Picture {
    let top = -(snow.height() * 1.45 + MARGIN).ceil();
    let area = Area {
        left: 0.0,
        top,
        width: snow.card.width,
        height: DEEPEST + MARGIN - top,
    };
    fill(
        area,
        scale,
        Finish::Whole,
        |x| snow.at(x),
        |x, y, _| card_colour(snow, x, y),
    )
}

/// What lies in front of the figure: its caps, and the card's snow over its
/// feet. No picture reaches above `ceiling`, the window's upper edge.
pub fn front_picture(card: &CardSnow, figure: &Figure, ceiling: f32, scale: f32) -> Picture {
    let top = (figure.stand.top - 20.0).max(ceiling);
    let area = Area {
        left: figure.stand.left,
        top,
        width: figure.stand.size,
        height: DEEPEST + MARGIN - top,
    };
    let feet = FeetSnow { snow: card, figure };
    let mut picture = fill(
        area,
        scale,
        Finish::Bare,
        |x| feet.at(x),
        |x, y, upper| {
            // A light rim that ends beside the feet, where this picture
            // meets the same snow behind it.
            let along = smoothstep(feet.along(x, 8.0, 30.0));
            let below = (y - upper).max(0.0) / (6.0 * figure.scale);
            mix(
                card_colour(card, x, y),
                WHITE,
                0.95 * (-below).exp() * along,
            )
        },
    );
    for index in 0..figure.surfaces.len() {
        let cap = Cap::new(figure, index, card.growth, card.noise, top + 3.0);
        let painted = fill(
            area,
            scale,
            Finish::Whole,
            |x| cap.at(x),
            |x, y, upper| {
                let foot = upper + cap.height * 1.5 + cap.overlap;
                body_colour(card.noise, x, y, upper - 1.0, foot)
            },
        );
        image::imageops::overlay(&mut picture.pixels, &painted.pixels, 0, 0);
    }
    picture
}

/// The colour of the card's snow. The snow in front of the feet has it too,
/// so no seam shows between the two.
fn card_colour(snow: &CardSnow, x: f32, y: f32) -> Rgb {
    let colour = body_colour(snow.noise, x, y, -snow.height() * 1.3, 6.0);
    let Some(figure) = snow.figure else {
        return colour;
    };
    // The figure's soft shade on the snow it stands in.
    let (first, last) = figure.feet;
    let across = (x - (first + last) / 2.0) / ((last - first) / 2.0 + 20.0 * figure.scale);
    let down = (y - figure.stand.ground + 9.0 * figure.scale) / 20.0;
    let near = (1.0 - across.hypot(down)).clamp(0.0, 0.6) / 0.6;
    mix(colour, FIGURE_SHADE, 0.34 * near)
}

/// White at `top`, bluish at `foot`, with soft hollows below the surface.
fn body_colour(noise: Noise, x: f32, y: f32, top: f32, foot: f32) -> Rgb {
    let depth = ((y - top) / (foot - top)).clamp(0.0, 1.0);
    let base = if depth < 0.45 {
        mix(WHITE, PALE, depth / 0.45)
    } else {
        mix(PALE, FOOT, (depth - 0.45) / 0.55)
    };
    let hollow = smoothstep(noise.at(x / 24.0, y / 14.0) * 2.4 - 0.8);
    mix(base, HOLLOW, 0.24 * hollow * smoothstep(depth * 1.2))
}

/// What the filling adds to the plain colours.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Finish {
    /// A light rim above, a fine outline and a shadow around.
    Whole,
    /// Only the outline below, for snow drawn over the same snow.
    Bare,
}

/// Fills the columns between `edges` with `colour(x, y, upper edge)`. A
/// pixel an edge runs through is covered in part, so no edge is jagged.
fn fill(
    area: Area,
    scale: f32,
    finish: Finish,
    edges: impl Fn(f32) -> Edges,
    colour: impl Fn(f32, f32, f32) -> Rgb,
) -> Picture {
    let columns = (area.width * scale).round() as u32;
    let rows = (area.height * scale).round() as u32;
    let mut pixels = RgbaImage::new(columns, rows);
    for column in 0..columns {
        let x = area.left + (column as f32 + 0.5) / scale;
        let Edges { upper, lower } = edges(x);
        if lower - upper < 0.3 {
            continue;
        }
        let from = ((upper - area.top - 3.0) * scale).floor().max(0.0) as u32;
        let to = (((lower - area.top + MARGIN) * scale).ceil() as u32).min(rows);
        for row in from..to {
            let y = area.top + (row as f32 + 0.5) / scale;
            let plain = colour(x, y, upper);
            pixels.put_pixel(column, row, pixel(y, upper, lower, plain, scale, finish));
        }
    }
    Picture { area, pixels }
}

fn pixel(y: f32, upper: f32, lower: f32, plain: Rgb, scale: f32, finish: Finish) -> Rgba<u8> {
    // Points inside the snow, negative outside.
    let inside = (y - upper).min(lower - y);
    let cover = (inside * scale + 0.5).clamp(0.0, 1.0);
    let (rim, outline, shadow) = match finish {
        Finish::Whole => {
            let reach = if y > lower { 2.4 } else { 0.8 };
            (
                0.8 * (1.0 - (y - upper - 1.4).abs() / 1.4).max(0.0),
                inside,
                0.34 * (inside.min(0.0) / reach).exp(),
            )
        }
        Finish::Bare => (0.0, lower - y, 0.0),
    };
    let snow = mix(plain, WHITE, rim);
    let snow = mix(snow, OUTLINE, 0.55 * (1.0 - outline / 0.8).clamp(0.0, 1.0));
    let alpha = cover + shadow * (1.0 - cover);
    let [red, green, blue] = mix(SHADOW, snow, cover / alpha.max(0.001));
    Rgba([red as u8, green as u8, blue as u8, (alpha * 255.0) as u8])
}

fn mix(from: Rgb, to: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|channel| from[channel] + (to[channel] - from[channel]) * t)
}

#[cfg(test)]
#[path = "paint_tests.rs"]
mod tests;
