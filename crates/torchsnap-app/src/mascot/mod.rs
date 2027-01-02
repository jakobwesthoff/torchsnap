// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot without its drawing: which costume the launcher shows next,
//! where it stands and its pixels.
//!
//! The draw is a pure function of injected time, time zone location, random
//! source and data. Its caller asks for the clock and the location and
//! passes both in.
//!
//! - [`data`] reads the data files (`mascots.json`, `mascot-groups.json`
//!   and `occasions.json`) and runs the draw over them.
//! - [`figure`] opens the mascot set, places a variant above a card and
//!   decodes its image.
//! - [`holidays`], [`moon`] and [`nighttime`] decide whether an occasion
//!   holds, on [`astronomy`]'s formulas.
//! - [`conditions`] names those checks for `occasions.json`.
//! - [`pools`] builds the all-year and per-occasion pools from the data.
//! - [`selection`] draws from them and records what led to the result.

pub mod astronomy;
pub mod conditions;
pub mod data;
pub mod figure;
pub mod holidays;
pub mod moon;
pub mod nighttime;
pub mod pools;
pub mod selection;
