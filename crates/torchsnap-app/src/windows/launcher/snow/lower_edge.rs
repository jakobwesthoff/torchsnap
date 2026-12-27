// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How far down flakes are seen. The window is always as tall as the
//! tallest card needs, so a short card would have snow far below it.

/// How far below the card the last flake is seen.
const BELOW_CARD: f32 = 120.0;
/// After this many seconds a third of the way to a new place is left.
const FOLLOWS: f32 = 0.33;

/// The height at which the last flake fades. The card changes its height
/// at once; the edge glides after it, so that no flake pops in or out.
pub struct LowerEdge {
    y: f32,
    /// When it was at `y`, in seconds since the opening.
    seconds: f32,
}

impl LowerEdge {
    /// The edge at the opening, below a card that ends at `card_bottom`.
    pub fn below(card_bottom: f32) -> Self {
        Self {
            y: card_bottom + BELOW_CARD,
            seconds: 0.0,
        }
    }

    /// Glides towards its place below a card that ends at `card_bottom` and
    /// returns where it is at `seconds`.
    pub fn follow(&mut self, card_bottom: f32, seconds: f32) -> f32 {
        let place = card_bottom + BELOW_CARD;
        let passed = (seconds - self.seconds).max(0.0);
        self.y = place + (self.y - place) * (-passed / FOLLOWS).exp();
        self.seconds = seconds;
        self.y
    }
}

#[cfg(test)]
#[path = "lower_edge_tests.rs"]
mod tests;
