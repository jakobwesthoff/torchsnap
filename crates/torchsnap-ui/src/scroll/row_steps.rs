// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wheel and trackpad deltas turned into whole rows, for the lists that
//! scroll by rows: the renderer's collections and a list of search
//! results.

use gpui::{ScrollDelta, TouchPhase};

/// The part of a row the wheel has moved but not yet scrolled. A list
/// keeps one per scroll area across events.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct RowSteps {
    /// Rows towards the end of the list, positive, or towards its start,
    /// negative; always less than one whole row.
    pending: f32,
}

/// How close to a whole row the gathered parts count as that row. Float
/// sums of a trackpad's small deltas land a hair under the whole.
const NEARLY_WHOLE: f32 = 1e-3;

impl RowSteps {
    /// The whole rows the vertical part of `delta` moves the list, towards
    /// its end when positive. A wheel moves one row per line. A trackpad's
    /// pixels gather until they make a row of `row_height`, so slow motion
    /// still scrolls and a fast swipe moves several rows at once.
    pub fn take(&mut self, delta: ScrollDelta, row_height: f32, phase: TouchPhase) -> i32 {
        // A new gesture starts from nothing, so the rest of the last one
        // does not tip the first small motion over a row.
        if phase == TouchPhase::Started {
            self.pending = 0.0;
        }
        // GPUI counts a scroll towards the end of the list as negative.
        let rows = match delta {
            ScrollDelta::Lines(lines) => -lines.y,
            ScrollDelta::Pixels(_) if row_height <= 0.0 => return 0,
            ScrollDelta::Pixels(pixels) => -f32::from(pixels.y) / row_height,
        };
        if rows == 0.0 {
            return 0;
        }
        // Turning back answers at once instead of first undoing what the
        // other way had gathered.
        if self.pending != 0.0 && self.pending.signum() != rows.signum() {
            self.pending = 0.0;
        }
        self.pending += rows;
        let whole = (self.pending + NEARLY_WHOLE.copysign(self.pending)).trunc();
        self.pending -= whole;
        if self.pending.abs() < NEARLY_WHOLE {
            self.pending = 0.0;
        }
        whole as i32
    }
}

#[cfg(test)]
#[path = "row_steps_tests.rs"]
mod tests;
