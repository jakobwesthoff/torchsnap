// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Smooth random numbers that are the same for the same seed: Perlin noise
//! (Ken Perlin, "An Image Synthesizer", 1985). Every corner of a unit grid
//! gets a random direction, and a point's value blends what the four corners
//! around it say about its offset from them.

use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy)]
pub struct Noise {
    seed: u32,
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// An even random number from 0 to 1 for `index`, unrelated to that of
    /// its neighbours.
    pub fn random(self, index: i32) -> f32 {
        // A multiply-xorshift mix; its last bits are as random as its first.
        let mut bits = (index as u32)
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(self.seed.wrapping_mul(0x85EB_CA6B));
        bits ^= bits >> 15;
        bits = bits.wrapping_mul(0x2C1B_3C6D);
        bits ^= bits >> 12;
        bits = bits.wrapping_mul(0x297A_2D39);
        bits ^= bits >> 15;
        bits as f32 / u32::MAX as f32
    }

    /// Perlin noise at a point, from 0 to 1 with 0.5 in the middle.
    pub fn at(self, x: f32, y: f32) -> f32 {
        let (left, top) = (x.floor(), y.floor());
        let (dx, dy) = (x - left, y - top);
        let corner = |right: i32, down: i32| {
            let index = (left as i32 + right).wrapping_add((top as i32 + down).wrapping_mul(7919));
            let (sin, cos) = (self.random(index) * TAU).sin_cos();
            cos * (dx - right as f32) + sin * (dy - down as f32)
        };
        let (across, along) = (fade(dx), fade(dy));
        let upper = lerp(corner(0, 0), corner(1, 0), across);
        let lower = lerp(corner(0, 1), corner(1, 1), across);
        // Unit directions keep the blend within half the square root of 2.
        0.5 + lerp(upper, lower, along) / std::f32::consts::SQRT_2
    }

    /// The outline of settled snow, around 0.5: long waves with finer ones
    /// on top. Each wave reads the noise halfway between two grid rows,
    /// since on a row every corner is 0.5.
    pub fn wave(self, x: f32) -> f32 {
        let of = |length: f32, row: f32| self.at(x / length, row + 0.5);
        (of(95.0, 0.0) + 0.45 * of(38.0, 1.0) + 0.15 * of(15.0, 2.0)) / 1.6
    }
}

/// Perlin's later blend curve, whose slope and bend are 0 at both ends.
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

#[cfg(test)]
#[path = "noise_tests.rs"]
mod tests;
