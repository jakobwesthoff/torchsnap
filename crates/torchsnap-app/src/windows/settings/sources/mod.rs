// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `PageSource` implementations: where a page's values, stats and actions
//! come from. `HostSource` serves the host's own pages and `GadgetSource`
//! a gadget's.

pub mod gadget;
pub mod host;
