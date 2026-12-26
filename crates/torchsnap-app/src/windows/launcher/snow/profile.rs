// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How high the snow lies: an upper and a lower edge for every x.
//!
//! Lengths are points from the card's top left corner, y down. Nothing here
//! knows pixels, time or the window.

use super::figure::Figure;
use super::noise::Noise;

/// Full snow on the card, on a figure, and in front of its feet.
const CARD_SNOW_HEIGHT: f32 = 22.0;
const CAP_HEIGHT: f32 = 12.0;
const FEET_HEIGHT: f32 = 16.0;

/// The snow between two edges at one x; none where they meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edges {
    pub upper: f32,
    pub lower: f32,
}

impl Edges {
    const NONE: Self = Self {
        upper: 0.0,
        lower: 0.0,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Card {
    pub width: f32,
    pub corner_radius: f32,
}

/// The snow on the card's upper edge.
pub struct CardSnow<'a> {
    pub card: Card,
    /// From 0 for none to 1 for full.
    pub growth: f32,
    pub noise: Noise,
    pub figure: Option<&'a Figure>,
    /// Parted in the middle, as it is when both halves slide off.
    pub parted: bool,
}

impl CardSnow<'_> {
    pub fn height(&self) -> f32 {
        CARD_SNOW_HEIGHT * self.growth
    }

    pub fn at(&self, x: f32) -> Edges {
        let height = self.height();
        let base = self.card_top(x);
        let round = quarter_circle(self.to_end(x) / (height * 0.9).max(4.0));
        let overhang = (3.0 + 2.0 * self.growth) * ripple(self.noise, x) + 0.6;
        let lower = base + overhang * round;
        Edges {
            upper: base - height * lumps(self.noise, x, 0.9) * round,
            lower: lower + self.dip_at_feet(x, lower),
        }
    }

    fn to_side(&self, x: f32) -> f32 {
        x.min(self.card.width - x).max(0.0)
    }

    fn to_middle(&self, x: f32) -> f32 {
        (x - self.card.width / 2.0).abs()
    }

    fn to_end(&self, x: f32) -> f32 {
        if self.parted {
            self.to_side(x).min(self.to_middle(x))
        } else {
            self.to_side(x)
        }
    }

    /// The card's upper edge: 0, and lower in its round corners.
    fn card_top(&self, x: f32) -> f32 {
        let radius = self.card.corner_radius;
        let run = (radius - self.to_side(x)).max(0.0);
        radius - (radius * radius - run * run).sqrt()
    }

    /// How much further down the snow reaches around the feet, so that the
    /// figure stands in it.
    fn dip_at_feet(&self, x: f32, lower: f32) -> f32 {
        let Some(figure) = self.figure else {
            return 0.0;
        };
        let deep = figure.stand.ground + (1.0 + 5.0 * self.noise.at(x / 21.0, 40.5)) * figure.scale;
        let beside = (figure.feet.0 - x).max(x - figure.feet.1).max(0.0);
        let near = smoothstep(1.0 - beside / (75.0 * figure.scale));
        let parted = if self.parted {
            (self.to_middle(x) / 40.0).min(1.0)
        } else {
            1.0
        };
        (deep - lower).max(0.0) * near * (self.growth * 1.6).min(1.0) * parted
    }
}

/// The card's snow once more in front of the feet: its lower edge is that of
/// the card's snow, its upper one covers the feet.
pub struct FeetSnow<'a> {
    pub snow: &'a CardSnow<'a>,
    pub figure: &'a Figure,
}

impl FeetSnow<'_> {
    pub fn at(&self, x: f32) -> Edges {
        if !(0.0..self.snow.card.width).contains(&x) {
            return Edges::NONE;
        }
        let Self { snow, figure } = self;
        let edges = snow.at(x);
        // Higher towards the outer edges, as if the feet had pressed it aside.
        let bank = (1.0 - self.along(x, 0.0, 26.0)).powi(2) * 4.0;
        let mound = FEET_HEIGHT * (0.6 + 0.5 * snow.noise.at(x / 29.0, 30.5));
        let line = figure.stand.ground - (mound + bank) * snow.growth * figure.scale;
        Edges {
            upper: line.max(edges.upper + 0.5).min(edges.lower),
            lower: edges.lower,
        }
    }

    /// From 0 at `outside` points beside the feet to 1 over `length`.
    pub fn along(&self, x: f32, outside: f32, length: f32) -> f32 {
        let (first, last) = self.figure.feet;
        let inside = (x - first).min(last - x) + outside * self.figure.scale;
        (inside / (length * self.figure.scale)).clamp(0.0, 1.0)
    }
}

/// A cap on one surface of the figure.
pub struct Cap<'a> {
    surface: &'a [(f32, f32)],
    noise: Noise,
    /// Where in the noise this cap lies, so that no two look the same.
    offset: f32,
    pub height: f32,
    pub overlap: f32,
}

impl<'a> Cap<'a> {
    /// The cap on surface `index` that stays below `ceiling`.
    pub fn new(figure: &'a Figure, index: usize, growth: f32, noise: Noise, ceiling: f32) -> Self {
        let surface = figure.surfaces[index].as_slice();
        let length = surface[surface.len() - 1].0 - surface[0].0;
        let highest = surface.iter().map(|point| point.1).fold(f32::MAX, f32::min);
        Self {
            surface,
            noise,
            offset: index as f32 * 300.0,
            height: (CAP_HEIGHT * growth * figure.scale)
                .min(length * 0.34)
                .min(((highest - ceiling) / 1.35).max(1.0)),
            overlap: 2.2 * figure.scale * (0.5 + growth),
        }
    }

    pub fn at(&self, x: f32) -> Edges {
        let (first, last) = (self.surface[0].0, self.surface[self.surface.len() - 1].0);
        if !(first..=last).contains(&x) {
            return Edges::NONE;
        }
        let step = (last - first) / (self.surface.len() - 1) as f32;
        let base = self.surface[((x - first) / step) as usize].1;
        let round = quarter_circle((x - first).min(last - x) / (self.height * 1.1).max(4.0));
        let place = x + self.offset;
        Edges {
            upper: base - self.height * lumps(self.noise, place, 0.7) * round,
            lower: base + (self.overlap * ripple(self.noise, place) + 0.6) * round,
        }
    }
}

/// The uneven height of settled snow, around 1.
fn lumps(noise: Noise, x: f32, strength: f32) -> f32 {
    1.0 + (noise.wave(x) - 0.5) * strength
}

/// The uneven lower edge, around 0.8.
fn ripple(noise: Noise, x: f32) -> f32 {
    0.35 + 0.9 * noise.at(x / 33.0, 20.5)
}

/// From 0 at `t` 0 to 1 at 1 and beyond, along a quarter of a circle.
fn quarter_circle(t: f32) -> f32 {
    let rest = 1.0 - t.clamp(0.0, 1.0);
    (1.0 - rest * rest).sqrt()
}

pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
