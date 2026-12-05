// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::error::{ManifestError, ManifestPath};
use super::{GadgetIcon, Manifest};
use crate::gadget_path::validate_gadget_path;

/// Walk every path-like field of a parsed manifest and run
/// it through [`validate_gadget_path`]. Rejects any manifest
/// that references an absolute path, a traversal, a Windows-
/// style prefix, a backslash, or a NUL byte. Called from
/// [`Manifest::parse`] — no caller needs to invoke it
/// directly.
///
/// Fields covered:
///
/// - `gadget.wasm`
/// - `gadget.icon` (Asset variant only — `heroicons:…` is
///   not a path and is skipped).
/// - Every entry in `storage.sql.migrations`.
///
/// `[frontend]` tables are not read (ADR 78), so the paths they
/// name are not checked either.
pub(super) fn validate_manifest_paths(manifest: &Manifest) -> Result<(), ManifestError> {
    validate_gadget_path(&manifest.gadget.wasm)
        .map_err(|source| ManifestError::invalid_path(ManifestPath::GadgetWasm, source))?;

    if let GadgetIcon::Asset(ref path) = manifest.gadget.icon {
        validate_gadget_path(path)
            .map_err(|source| ManifestError::invalid_path(ManifestPath::GadgetIcon, source))?;
    }

    if let Some(ref storage) = manifest.storage
        && let Some(ref sql) = storage.sql
    {
        for path in &sql.migrations {
            validate_gadget_path(path).map_err(|source| {
                ManifestError::invalid_path(ManifestPath::SqlMigration(path.clone()), source)
            })?;
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
