// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The implementations macOS and Linux share. What differs between the
//! two is a private `cfg` pair inside the module that needs it.

pub(crate) mod open_runner;
pub mod single_instance;
pub(crate) mod system_tool;
