// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget source
//
// Where a gadget's files come from and how its paths and command
// arguments are checked, without the WASM engine:
//
// - `source`          abstraction over how gadget files are read
// - `source_registry` the sources of the registered gadgets
// - `discovery`       enumerates gadget search roots and entries
// - `path_safety`     canonical-under-root path resolution
// - `argv_matcher`    matches a command's arguments against the
//                     rules of a gadget's manifest
// =========================================================

pub mod argv_matcher;
pub mod discovery;
pub mod path_safety;
pub mod source;
pub mod source_registry;
#[cfg(any(test, feature = "test-support"))]
pub mod test_helpers;
