// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seasonal mascot draw: which costume the launcher shows next.
//!
//! Everything here is a pure function of injected time, time zone
//! location, random source and data. The caller reads the data files
//! (`mascots.json`, `mascot-groups.json`, `occasions.json` and
//! `timezone-coordinates.json`), asks the system for the clock and the
//! zone, and passes both in.
//!
//! - [`holidays`], [`moon`] and [`nighttime`] decide whether an occasion
//!   holds, on [`astronomy`]'s formulas.
//! - [`conditions`] names those checks for `occasions.json`.
//! - [`pools`] builds the all-year and per-occasion pools from the data.
//! - [`selection`] draws from them and records what led to the result.

pub mod astronomy;
pub mod conditions;
pub mod holidays;
pub mod moon;
pub mod nighttime;
pub mod pools;
pub mod selection;
