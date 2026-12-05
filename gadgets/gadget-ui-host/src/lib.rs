// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's side of gadget UI: reading an untrusted gadget's trees of
//! layout primitives (`FromWire`, with the root they are read as), indexing
//! a checked tree for the host's tables (`index`), and validating the rows
//! of a search response or a published catalog (`model`).
//!
//! A gadget never depends on this crate. The types it writes live in the
//! kit (`torchsnap-ui-kit`) and in `torchsnap-gadget-ui`; this crate decodes
//! and checks them.

mod decode;
pub mod index;
mod primitive_check;
mod report;
mod rows;
mod valid_rows;

#[cfg(test)]
mod caps_tests;
#[cfg(test)]
mod corpus_tests;
#[cfg(test)]
mod decode_tests;
#[cfg(test)]
mod resolve_tests;
#[cfg(test)]
mod test_support;

pub use primitive_check::{FromWire, Root};
pub use report::{Caps, Checked, Diagnostic, DiagnosticKind, Refusal, RefusalKind};

/// The validator of rows, the rows it hands out and what it reports,
/// together with the model crate's types: the names the host, the SDK's
/// test harness and the tests of this crate use. Nothing here is promised
/// to stay as it is.
pub mod model {
    pub use crate::report::{Caps, Checked, Diagnostic, DiagnosticKind, Refusal, RefusalKind};
    pub use crate::rows::{
        Icons, KeepIcons, Resolve, validate_catalog, validate_results, validate_results_with,
    };
    pub use crate::valid_rows::{ValidItem, ValidItemParts, ValidResults};
    pub use torchsnap_gadget_ui::model::*;
}
