// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a caller of the controls imports to use their shared states:
//! `use <this crate>::prelude::*;`. Without it `.disabled(..)`,
//! `.selected(..)` and `.small()` do not resolve.

pub use crate::traits::{Disableable, Selectable, Sizable};
pub use torchsnap_ui_kit::components::ButtonSize;
