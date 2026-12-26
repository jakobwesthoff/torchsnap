// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads from a figure's picture where snow can lie on it.
//!
//! Lengths are points from the card's top left corner, y down, unless a
//! name says pixels.

use image::RgbaImage;

/// The picture the distances below are tuned at, in pixels, and its size on
/// screen in points.
const TUNED_PIXELS: usize = 384;
const TUNED_SIZE: f32 = 192.0;
/// The alpha from which a pixel counts as the figure.
const OPAQUE: u8 = 200;
/// The steepest outline that holds snow, as rise over run.
const STEEPEST: f32 = 1.5;

/// Where a figure's square picture stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    pub left: f32,
    pub top: f32,
    pub size: f32,
    /// The line its feet stand on.
    pub ground: f32,
}

/// A figure as the snow sees it.
pub struct Figure {
    pub stand: Stand,
    /// 1 for the large mascot, smaller for the sidekick.
    pub scale: f32,
    /// The outer edges of what touches the ground.
    pub feet: (f32, f32),
    /// The runs of the outline that hold a cap, as points one pixel apart.
    pub surfaces: Vec<Vec<(f32, f32)>>,
}

impl Figure {
    pub fn read(pixels: &RgbaImage, stand: Stand) -> Self {
        let reader = Reader::new(pixels, stand);
        Self {
            stand,
            scale: stand.size / TUNED_SIZE,
            feet: reader.feet(),
            surfaces: reader.surfaces(),
        }
    }
}

struct Reader<'a> {
    pixels: &'a RgbaImage,
    stand: Stand,
    side: usize,
    /// Points per pixel.
    unit: f32,
}

impl<'a> Reader<'a> {
    fn new(pixels: &'a RgbaImage, stand: Stand) -> Self {
        let side = pixels.width() as usize;
        Self {
            pixels,
            stand,
            side,
            unit: stand.size / side as f32,
        }
    }

    /// A distance tuned at `TUNED_PIXELS`, in this picture's pixels.
    fn tuned(&self, pixels: usize) -> usize {
        (pixels * self.side / TUNED_PIXELS).max(1)
    }

    fn is_opaque(&self, x: usize, y: usize) -> bool {
        self.pixels.get_pixel(x as u32, y as u32).0[3] >= OPAQUE
    }

    /// The outline seen from above, cut where it is steep or jumps, without
    /// pieces too short for a cap and those down at the feet.
    fn surfaces(&self) -> Vec<Vec<(f32, f32)>> {
        let outline: Vec<Option<usize>> = (0..self.side)
            .map(|x| (0..self.side).find(|&y| self.is_opaque(x, y)))
            .collect();
        let shortest = self.tuned(22);
        let lowest = self.stand.ground - 28.0 * self.stand.size / TUNED_SIZE;
        self.runs(&outline)
            .into_iter()
            .filter(|run| run.len() >= shortest)
            .map(|run| self.smoothed(&run))
            .filter(|run| run[run.len() / 2].1 < lowest)
            .collect()
    }

    fn runs(&self, outline: &[Option<usize>]) -> Vec<Vec<(usize, usize)>> {
        let reach = self.tuned(4);
        let jump = self.tuned(7);
        let is_flat = |x: usize| {
            let before = outline[x.saturating_sub(reach)];
            let after = outline[(x + reach).min(self.side - 1)];
            before.zip(after).is_some_and(|(before, after)| {
                before.abs_diff(after) as f32 <= STEEPEST * (2 * reach) as f32
            })
        };
        let mut runs: Vec<Vec<(usize, usize)>> = Vec::new();
        let mut run: Vec<(usize, usize)> = Vec::new();
        for (x, top) in outline.iter().enumerate() {
            let point = top.filter(|_| is_flat(x)).map(|y| (x, y));
            let joins = point
                .is_some_and(|(_, y)| run.last().is_none_or(|&(_, last)| y.abs_diff(last) <= jump));
            if !joins && !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            run.extend(point);
        }
        runs.push(run);
        runs
    }

    /// The run in points, each the mean of its neighbourhood, so that fur
    /// and feathers do not show in the snow.
    fn smoothed(&self, run: &[(usize, usize)]) -> Vec<(f32, f32)> {
        let reach = self.tuned(5);
        run.iter()
            .enumerate()
            .map(|(at, &(x, _))| {
                let near = &run[at.saturating_sub(reach)..(at + reach + 1).min(run.len())];
                let mean = near.iter().map(|&(_, y)| y as f32).sum::<f32>() / near.len() as f32;
                (
                    self.stand.left + x as f32 * self.unit,
                    self.stand.top + mean * self.unit,
                )
            })
            .collect()
    }

    /// The first and last column with something of the figure just above
    /// the ground. A figure that hovers counts as standing in its middle.
    fn feet(&self) -> (f32, f32) {
        let ground = ((self.stand.ground - self.stand.top) / self.unit).round() as usize;
        let ground = ground.min(self.side);
        let rows = ground.saturating_sub(self.tuned(26))..ground;
        let mut standing = (0..self.side).filter(|&x| rows.clone().any(|y| self.is_opaque(x, y)));
        let first = standing.next().unwrap_or(self.side / 2);
        let last = standing.next_back().unwrap_or(first);
        let to_points = |x: usize| self.stand.left + x as f32 * self.unit;
        (to_points(first), to_points(last))
    }
}

#[cfg(test)]
#[path = "figure_tests.rs"]
mod tests;
