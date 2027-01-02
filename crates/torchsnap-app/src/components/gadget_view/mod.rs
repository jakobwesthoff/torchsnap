// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view, as the launcher and a gadget's settings page both show
//! it. [`owner`] answers the renderer for one frame and [`keyboard`] holds
//! the selection and the moves of the keys.

pub mod keyboard;
pub mod owner;
