// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's side of gadget UI: the validator that checks the tree of an
//! untrusted gadget, the checked tree it produces, the vocabulary of kinds
//! and properties the host knows, and the traits through which a gadget's
//! tests validate as the host does.
//!
//! A gadget never depends on this crate. The author's side, `torchsnap-gadget-ui`,
//! holds the node types and builders; this crate decodes and checks the
//! trees they write.

mod check;
mod decode;
mod height;
pub mod placement;
mod primitive_check;
mod report;
mod valid;
mod valid_view;
mod validate;

#[cfg(test)]
mod caps_tests;
#[cfg(test)]
mod corpus_tests;
#[cfg(test)]
mod decode_tests;
#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod icon_tests;
#[cfg(test)]
mod key_path_tests;
#[cfg(test)]
mod pane_tests;
#[cfg(test)]
mod placement_table_tests;
#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod resolve_tests;
#[cfg(test)]
mod stats_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod valid_view_tests;
#[cfg(test)]
mod validate_tests;
#[cfg(test)]
mod window_matcher_tests;
#[cfg(test)]
mod window_tests;

pub use check::{ValidateContent, ValidateInline, ValidateView};
pub use height::estimate_valid_height;
pub use primitive_check::check_primitives;
pub use report::{Caps, Checked, Diagnostic, DiagnosticKind, Refusal, RefusalKind};

/// The validator, the validated trees and what they report, together
/// with the model crate's nodes and encoders: the names the host, the
/// SDK's test harness and the tests of this crate use. Nothing here is
/// promised to stay as it is.
pub mod model {
    pub use crate::check::{ValidateContent, ValidateInline, ValidateView};
    pub use crate::report::{Caps, Checked, Diagnostic, DiagnosticKind, Refusal, RefusalKind};
    pub use crate::valid::{
        ImageSource, ValidAccessory, ValidInline, ValidInlineParts, ValidItem, ValidItemParts,
        ValidKind, ValidNode, ValidResults,
    };
    pub use crate::valid_view::{
        Above, Filter, SectionRun, ValidCollection, ValidDetail, ValidEmpty, ValidPane, ValidSlot,
        ValidSplit, ValidView,
    };
    pub use crate::validate::{
        Icons, KeepIcons, Resolve, validate_catalog, validate_content, validate_content_with,
        validate_inline, validate_inline_with, validate_results, validate_results_with,
        validate_stats, validate_view, validate_view_with,
    };
    pub use torchsnap_gadget_ui::model::*;
}
