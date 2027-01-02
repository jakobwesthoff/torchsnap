// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One module per window, and [`tokens`] with the colours that only the
//! windows use. A window imports no other window; what several windows use
//! lies in [`crate::components`]. This file declares the modules and
//! re-exports nothing, so the architecture test can find every cross-window
//! path by the segments it is written with.

pub mod console;
pub mod launcher;
pub mod settings;
pub mod tokens;
pub mod update;
pub mod welcome;
