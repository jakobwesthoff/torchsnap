// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The falling flakes. Where a flake is follows from its number and the
//! time alone. Only how much of it a card of changing height lets be seen
//! is kept between frames.

use gpui::{
    App, Bounds, Hsla, IntoElement, Pixels, Size, Styled as _, TransformationMatrix, Window,
    canvas, point, px, size,
};

use super::noise::Noise;
use crate::windows::tokens::AppColors;

const FLAKES: i32 = 90;
/// Every so many flakes one falls in front of the figure.
const FRONT_EVERY: i32 = 5;
/// The strip along each side of the window in which flakes fade, so that
/// none is cut off by the window.
const FADE: f32 = 40.0;
/// How far outside the window a flake starts and ends.
const OUTSIDE: f32 = 8.0;
/// How far below the card the last flake is seen.
const BELOW_CARD: f32 = 120.0;
/// A round spot with a soft edge, tinted when it is painted.
const SPOT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><radialGradient id="g"><stop offset="0"/><stop offset=".45" stop-opacity=".85"/><stop offset="1" stop-opacity="0"/></radialGradient><circle cx="8" cy="8" r="8" fill="url(#g)"/></svg>"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Behind the card.
    Back,
    /// In front of the figure. These flakes fade above the card, so none
    /// crosses its text.
    Front { card_top: Pixels },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flake {
    x: f32,
    y: f32,
    radius: f32,
    opacity: f32,
    /// In points a second.
    speed: f32,
}

impl Flake {
    fn can_be_seen(&self) -> bool {
        self.opacity > 0.02
    }
}

/// How much of each flake the card lets be seen, from 0 to 1. A flake that
/// falls towards the lower edge of the snow fades as it goes. When the card
/// changes its height, the flakes that are past the new edge fade where they
/// are, each as fast as it would have on its way there.
#[derive(Default)]
pub struct Shown {
    parts: Vec<f32>,
    seconds: f32,
}

impl Shown {
    /// Fades `flakes`, always the same ones in the same order, below a card
    /// that ends at `card_bottom`.
    pub fn follow(&mut self, flakes: &mut [Flake], card_bottom: Pixels, seconds: f32) {
        let edge = card_bottom.as_f32() + BELOW_CARD;
        let goal = |flake: &Flake| ((edge - flake.y) / FADE).clamp(0.0, 1.0);
        if self.parts.is_empty() {
            self.parts = flakes.iter().map(goal).collect();
        }
        let passed = seconds - std::mem::replace(&mut self.seconds, seconds);
        for (flake, part) in flakes.iter_mut().zip(&mut self.parts) {
            let step = (passed * flake.speed / FADE).max(0.0);
            *part += (goal(flake) - *part).clamp(-step, step);
            flake.opacity *= *part;
        }
    }
}

/// The flakes of `layer` in `window`, `seconds` into the snowfall. A layer has
/// the same flakes in the same order at every moment.
pub fn flakes(layer: Layer, seconds: f32, noise: Noise, window: Size<Pixels>) -> Vec<Flake> {
    let is_front = |index: &i32| index % FRONT_EVERY == 0;
    let all = 0..FLAKES;
    match layer {
        Layer::Back => all
            .filter(|index| !is_front(index))
            .map(|index| flake(index, seconds, noise, window))
            .collect(),
        Layer::Front { card_top } => all
            .filter(is_front)
            .map(|index| {
                let mut flake = flake(index, seconds, noise, window);
                let above_card = card_top.as_f32() - 14.0 - flake.y;
                flake.opacity *= (above_card / 24.0).clamp(0.0, 1.0);
                flake
            })
            .collect(),
    }
}

/// Draws `flakes` over the whole window.
pub fn drawn(flakes: Vec<Flake>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            for flake in flakes.iter().filter(|flake| flake.can_be_seen()) {
                paint(flake, bounds, window, cx);
            }
        },
    )
    .absolute()
    .size_full()
}

fn flake(index: i32, seconds: f32, noise: Noise, window: Size<Pixels>) -> Flake {
    let (width, height) = (window.width.as_f32(), window.height.as_f32());
    // The flake's own numbers: how near it is, where it starts, its sway.
    let of = |trait_index: i32| noise.random(index * 16 + trait_index);
    let near = of(0).powf(1.6);
    let phase = of(2) * 9.0;

    let way = height + 2.0 * OUTSIDE;
    let speed = 13.0 + 30.0 * near;
    let fallen = of(1) * way + speed * seconds;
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
        speed,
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
        log::debug!(reason:% = format_args!("{error:#}"); "Could not draw a snowflake: {error:#}");
    }
}

#[cfg(test)]
#[path = "falling_tests.rs"]
mod tests;
