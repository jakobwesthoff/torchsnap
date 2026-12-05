// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget Manifest
//
// The `manifest.toml` of every gadget: its schema and every
// check that reads it live in `torchsnap-gadget-manifest`,
// which the SDK's test harness calls too (ADR 0103). This
// module names them where the host's code finds them, and
// keeps what only the host does with a manifest: the prefix
// rules for a gadget's code and finding the manifest error
// in a failed load. The capability requests built from the
// permission tables live in `caps::conversions`.
// =========================================================

pub use torchsnap_gadget_manifest::{
    ArgvConstraint, CommandPermissionDef, ConstraintSite, EntryRef, GadgetIcon, GadgetId,
    GadgetIdError, GadgetMeta, ItemId, Manifest, ManifestError, ManifestPath, PermissionError,
    PermissionsDef, ScheduleDef, ShortcutDef, StorageDef, ValueSpot, api, validate_entry_id,
    validate_gadget_id,
};

pub mod prefix_rules;

/// The error of a failed gadget load that tells where in the manifest
/// the problem sits, if the chain holds one. Its own message names the
/// location and its sources hold the cause, so the whole of it, not the
/// root cause, is what an author needs to read.
pub fn located<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a (dyn std::error::Error + 'static)> {
    torchsnap_base::error::find_source::<ManifestError>(error)
        .map(|found| found as _)
        .or_else(|| {
            torchsnap_base::error::find_source::<PermissionError>(error).map(|found| found as _)
        })
}

#[cfg(test)]
mod header_tests;

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests;
