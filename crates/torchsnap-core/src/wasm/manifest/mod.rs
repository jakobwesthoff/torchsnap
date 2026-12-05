// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget Manifest
//
// The `manifest.toml` of every gadget: its schema and every
// check that reads it live in `torchsnap-gadget-manifest`,
// which the SDK's test harness calls too (ADR 0127). This
// module names them where the host's code finds them, and
// keeps what only the host does with a manifest: the prefix
// rules for a gadget's code, the capability requests built
// from its tables, and finding the manifest error in a
// failed load.
// =========================================================

#[cfg(test)]
pub(crate) use torchsnap_gadget_manifest::schedules;
pub use torchsnap_gadget_manifest::{
    ArgvConstraint, CommandPermissionDef, ConstraintSite, GadgetIcon, GadgetId, GadgetIdError,
    GadgetMeta, Manifest, ManifestError, ManifestPath, PermissionError, PermissionsDef,
    ScheduleDef, ShortcutDef, StorageDef, ValueSpot, api, validate_entry_id, validate_gadget_id,
};
pub(crate) use torchsnap_gadget_manifest::{permissions, storage};

pub mod prefix_rules;

mod conversions;

#[cfg(test)]
mod error_texts;

#[cfg(test)]
mod page_error_texts;

/// Manifest and `.torchsnap` archive builders for tests. Public with the
/// `test-support` feature so the install tests of other crates can use them.
#[cfg(any(test, feature = "test-support"))]
pub mod test_helpers;

/// The error of a failed gadget load that tells where in the manifest
/// the problem sits, if the chain holds one. Its own message names the
/// location and its sources hold the cause, so the whole of it, not the
/// root cause, is what an author needs to read.
pub(crate) fn located<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a (dyn std::error::Error + 'static)> {
    crate::error::find_source::<ManifestError>(error)
        .map(|found| found as _)
        .or_else(|| crate::error::find_source::<PermissionError>(error).map(|found| found as _))
}

#[cfg(test)]
mod level_tests;

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests;
