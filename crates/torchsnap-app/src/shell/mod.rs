// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Windows as the rest of the app sees them: ids, open requests and the
//! registry.

pub mod chrome;
pub mod fade;
pub mod key_source;
pub mod overlay;
pub mod present;
pub mod registry;
pub mod spec;
pub mod surface;
#[cfg(test)]
pub mod testing;
