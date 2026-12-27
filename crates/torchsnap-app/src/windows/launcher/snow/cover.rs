// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much snow lies on the card, across openings of the launcher.

/// The pieces of a full cover.
const FULL: u32 = 12;

/// The snow that lies on the card. A bare card has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnowCover {
    /// From 1 to `FULL`.
    pieces: u32,
}

impl SnowCover {
    /// The cover after one more opening. Full snow is gone by then, and the
    /// opening leaves the first piece of the next cover.
    pub fn after(lying: Option<Self>) -> Self {
        lying
            .and_then(Self::with_another_piece)
            .unwrap_or(Self { pieces: 1 })
    }

    /// `None` when it is full.
    pub fn with_another_piece(self) -> Option<Self> {
        (!self.is_full()).then_some(Self {
            pieces: self.pieces + 1,
        })
    }

    pub fn is_full(self) -> bool {
        self.pieces == FULL
    }

    /// How far the snow has grown, from 0 to 1 when full. The first pieces
    /// add more than the last, so an early one is seen.
    pub fn growth(self) -> f32 {
        (self.pieces as f32 / FULL as f32).powf(0.8)
    }
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod tests;
