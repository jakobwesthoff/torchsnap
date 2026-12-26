// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a full cover leaves the card: it parts in the middle, and both
//! halves slide over the card's sides, tip down and fade.
//!
//! A pure function of time. It cuts a half into upright strips and says for
//! each where it is. The rest of the snow knows two things of the movement:
//! `mod.rs` mirrors the half for the other side, and `profile.rs` parts the
//! snow in the middle.

use super::noise::Noise;

/// The movement is over when the inner ends have passed the card's sides,
/// which follows from `PULL` and the card's width.
pub const SECONDS: f32 = 1.0;
/// When the next snow starts to grow on the card.
pub const NEXT_SNOW_AFTER: f32 = 0.8;
/// Speeds up like something let go: points per second squared.
const PULL: f32 = 430.0;
/// Snow fades from a little before the card's side to where the window
/// still has room beside the card.
const FADE_INSIDE: f32 = 10.0;
const FADE_OUTSIDE: f32 = 50.0;
/// The width of a fading strip. Snow that does not fade yet is one wide strip.
const STRIP: f32 = 1.0;
/// The larger, the flatter the snow leaves the card.
const TIP: f32 = 38.0;
/// How long the lumps are that tip together.
const LUMP: f32 = 60.0;

/// An upright strip of one half. Lengths are points from the card's side,
/// negative beside the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub from_side: f32,
    pub width: f32,
    /// How far the half has moved outwards.
    pub away: f32,
    pub down: f32,
    pub opacity: f32,
}

/// How much is left of the snow on the figure, from 1 to 0. It does not
/// slide, it is gone soon after the rest has started to.
pub fn left_on_figure(seconds: f32) -> f32 {
    (1.0 - seconds * 3.2).max(0.0)
}

/// The strips of a half that is `half` points long, `seconds` after it was
/// let go. `noise` belongs to the half and travels with it, so its lumps tip
/// one earlier and one later.
pub fn strips(seconds: f32, half: f32, noise: Noise) -> Vec<Strip> {
    let away = PULL * seconds * seconds;
    let inner_end = half - away;
    // The fade comes in with the movement, so the snow starts whole.
    let begun = (seconds * 8.0).min(1.0);
    let fading = ((FADE_INSIDE.min(inner_end) + FADE_OUTSIDE) / STRIP)
        .ceil()
        .max(0.0);
    let mut strips: Vec<Strip> = (0..fading as i32)
        .map(|index| {
            let from_side = index as f32 * STRIP - FADE_OUTSIDE;
            let visible = (from_side + STRIP / 2.0 + FADE_OUTSIDE) / (FADE_INSIDE + FADE_OUTSIDE);
            let beyond = (-from_side).max(0.0);
            let lump = 0.65 + 0.7 * noise.at((from_side + away) / LUMP, 0.5);
            Strip {
                from_side,
                width: STRIP.min(inner_end - from_side),
                away,
                down: beyond * beyond / TIP * lump,
                opacity: 1.0 - begun * (1.0 - visible),
            }
        })
        .collect();
    if inner_end > FADE_INSIDE {
        strips.push(Strip {
            from_side: FADE_INSIDE,
            width: inner_end - FADE_INSIDE,
            away,
            down: 0.0,
            opacity: 1.0,
        });
    }
    strips
}

#[cfg(test)]
#[path = "slide_tests.rs"]
mod tests;
