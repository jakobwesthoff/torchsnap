// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The falling flakes. Where a flake is follows from its number and the
//! time alone, so nothing is kept between frames.

use gpui::{
    App, Bounds, Hsla, IntoElement, Pixels, Size, Styled as _, TransformationMatrix, Window,
    canvas, point, px, size,
};

use super::noise::Noise;
use crate::tokens::AppColors;

const FLAKES: i32 = 90;
/// Every so many flakes one falls in front of the figure.
const FRONT_EVERY: i32 = 5;
/// The strip along each side of the window in which flakes fade, so that
/// none is cut off by the window.
const FADE: f32 = 40.0;
/// How far outside the window a flake starts and ends.
const OUTSIDE: f32 = 8.0;
/// A round spot with a soft edge, tinted when it is painted.
const SPOT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><radialGradient id="g"><stop offset="0"/><stop offset=".45" stop-opacity=".85"/><stop offset="1" stop-opacity="0"/></radialGradient><circle cx="8" cy="8" r="8" fill="url(#g)"/></svg>"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Behind the card. These flakes fade towards `lower_edge`.
    Back { lower_edge: Pixels },
    /// In front of the figure. These flakes fade above the card, so none
    /// crosses its text.
    Front { card_top: Pixels },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Flake {
    x: f32,
    y: f32,
    radius: f32,
    opacity: f32,
}

/// One layer of flakes over the whole window, `seconds` into the snowfall.
pub fn flakes(layer: Layer, seconds: f32, noise: Noise) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            for index in 0..FLAKES {
                if let Some(flake) = flake_in(layer, index, seconds, noise, bounds.size) {
                    paint(&flake, bounds, window, cx);
                }
            }
        },
    )
    .absolute()
    .size_full()
}

/// Flake `index` as `layer` shows it, or `None` when it belongs to the other
/// layer or cannot be seen.
fn flake_in(
    layer: Layer,
    index: i32,
    seconds: f32,
    noise: Noise,
    window: Size<Pixels>,
) -> Option<Flake> {
    let is_front = index % FRONT_EVERY == 0;
    let mut flake = flake(index, seconds, noise, window);
    match layer {
        Layer::Back { lower_edge } if !is_front => {
            let above_edge = lower_edge.as_f32() - flake.y;
            flake.opacity *= (above_edge / FADE).clamp(0.0, 1.0);
        }
        Layer::Front { card_top } if is_front => {
            let above_card = card_top.as_f32() - 14.0 - flake.y;
            flake.opacity *= (above_card / 24.0).clamp(0.0, 1.0);
        }
        _ => return None,
    }
    (flake.opacity > 0.02).then_some(flake)
}

fn flake(index: i32, seconds: f32, noise: Noise, window: Size<Pixels>) -> Flake {
    let (width, height) = (window.width.as_f32(), window.height.as_f32());
    // The flake's own numbers: how near it is, where it starts, its sway.
    let of = |trait_index: i32| noise.random(index * 16 + trait_index);
    let near = of(0).powf(1.6);
    let phase = of(2) * 9.0;

    let way = height + 2.0 * OUTSIDE;
    let fallen = of(1) * way + (13.0 + 30.0 * near) * seconds;
    let round = (fallen / way).floor();
    let y = fallen - round * way - OUTSIDE;

    // Each time round the flake falls somewhere else.
    let column = noise.random(index * 16 + 3 + round as i32 * 7919) * width;
    let sway = 13.0 * (seconds * 0.7 + phase).sin() + 20.0 * (seconds * 0.23 + phase * 3.0).sin();
    let x = column + sway * (0.4 + near);

    let to_side = x.min(width - x).min(y).min(height - y);
    Flake {
        x,
        y,
        radius: 1.0 + 2.1 * near,
        opacity: (0.4 + 0.6 * near) * (to_side / FADE).clamp(0.0, 1.0),
    }
}

fn paint(flake: &Flake, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let colours = AppColors::of(cx);
    // The halo keeps a white flake visible on a light desktop.
    spot(flake, 2.3, colours.snow_halo, bounds, window, cx);
    spot(flake, 1.5, colours.snow_flake, bounds, window, cx);
}

fn spot(
    flake: &Flake,
    spread: f32,
    colour: Hsla,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    // Every size is an entry in the sprite atlas; half points keep them few.
    let side = (flake.radius * spread * 4.0).ceil() / 2.0;
    // GPUI draws a sprite at whole pixels, which a slow flake would step
    // through. The rest of the way goes into the transformation.
    let scale = window.scale_factor();
    let corner = [
        (bounds.origin.x.as_f32() + flake.x - side / 2.0) * scale,
        (bounds.origin.y.as_f32() + flake.y - side / 2.0) * scale,
    ];
    let whole = corner.map(f32::floor);
    let rest = TransformationMatrix {
        translation: [corner[0] - whole[0], corner[1] - whole[1]],
        ..TransformationMatrix::unit()
    };
    let place = Bounds::new(
        point(px(whole[0] / scale), px(whole[1] / scale)),
        size(px(side), px(side)),
    );
    let colour = colour.opacity(flake.opacity);
    if let Err(error) =
        window.paint_svg(place, "snow/spot.svg".into(), Some(SPOT), rest, colour, cx)
    {
        log::debug!("a snowflake is not drawn: {error:#}");
    }
}

#[cfg(test)]
#[path = "falling_tests.rs"]
mod tests;
