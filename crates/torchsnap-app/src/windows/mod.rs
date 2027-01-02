// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One module per window. A window imports no other window; what several
//! windows use lies in [`crate::components`]. This file declares them and
//! re-exports nothing, so the architecture test can find every cross-window
//! path by the segments it is written with.

pub mod console;
pub mod launcher;
pub mod settings;
pub mod update;
pub mod welcome;
