// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snow in the launcher during winter. Flakes fall around the card, and with
//! every opening, and for as long as the launcher stays open, more snow lies
//! on it and on the figure. Full snow slides off when the launcher closes.
//!
//! An ornament of its own: the launcher asks [`begin`] for the snow of a
//! window that opens and paints the [`SnowLayers`] among its own elements.
//! The snow knows a figure only as a picture and a place to stand.
//!
//! - [`cover`] counts the snow, [`season`] knows the winter.
//! - [`figure`] reads an outline, [`profile`] computes from it how high the
//!   snow lies, [`paint`] turns that into a picture. This happens when the
//!   window opens and for each further piece.
//! - [`falling`] and [`slide`] say where flakes and sliding snow are at a
//!   time, and [`pace`] when the window is drawn again.
//! - [`winter_snow`] keeps the snow from one opening to the next and runs
//!   it in a window.

mod cover;
mod falling;
mod figure;
mod noise;
mod pace;
mod paint;
mod profile;
mod season;
mod slide;
mod winter_snow;

pub use figure::Stand;
pub use winter_snow::{Snow, SnowLayers, StandingFigure, begin, init};
