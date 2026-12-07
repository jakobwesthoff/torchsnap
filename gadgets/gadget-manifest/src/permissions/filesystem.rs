// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::Deserialize;

use super::super::error::PermissionError;
use crate::vars::{ParseTimeResolver, PathResolver, is_windows_drive_path};

/// `[permissions.filesystem]` — declares read-only filesystem paths
/// the gadget may access via the `fs` host import.
///
/// ```toml
/// [permissions.filesystem]
/// read = [
///     "${xdg-config}/myapp/config.toml",
///     "/var/lib/myapp/data/*.json",
/// ]
/// ```
///
/// Patterns accept `${...}` substitution tokens (validated
/// via `PathResolver`) and the glob metacharacters `*`
/// (single segment) and `**` (multi-segment).
///
/// `pick = true` lets the gadget ask the user for one file through the
/// system's file panel. The gadget gets a reader for exactly that file and
/// nothing else: it needs no `read` pattern, so a gadget may declare
/// `pick` alone.
///
/// ```toml
/// [permissions.filesystem]
/// pick = true
/// ```
///
/// A section that grants neither a `read` pattern nor `pick` is a
/// manifest authoring error.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsPermissionsDef {
    /// Patterns the gadget may read from. `${...}` tokens are
    /// preserved verbatim — substitution and glob compilation
    /// happen at bridge construction, when a `PathResolver`
    /// is available.
    #[serde(default)]
    pub read: Vec<String>,
    /// Whether the gadget may ask the user for a file (`filesystem::pick_file`).
    #[serde(default)]
    pub pick: bool,
}

impl FsPermissionsDef {
    /// Reject an empty read list and validate each pattern for
    /// traversal attempts and unknown substitution variables.
    pub(super) fn validate(self) -> Result<Self, PermissionError> {
        if self.read.is_empty() && !self.pick {
            return Err(PermissionError::NothingGranted);
        }
        for (index, pattern) in self.read.iter().enumerate() {
            validate_fs_pattern(pattern, index)?;
        }
        Ok(self)
    }
}

/// Parse-time syntactic validation of a `[permissions.filesystem]
/// read = [...]` entry. Covers the checks that depend only on
/// the literal string the user typed: non-empty, absolute, no `..`
/// traversal segments, well-formed `${...}` substitution
/// tokens. The unsupported-glob-metacharacter check lives in
/// `host::fs::compile_fs_patterns`, where it runs against the
/// post-substitution pattern — substitution variable braces
/// are then naturally distinguishable from glob braces.
fn validate_fs_pattern(pattern: &str, index: usize) -> Result<(), PermissionError> {
    if pattern.is_empty() {
        return Err(PermissionError::EmptyReadPattern { index });
    }

    // Every substitution variable resolves to an absolute directory, so a
    // pattern that starts with one is anchored. The drive-letter forms
    // cover Windows paths, which a manifest may list next to Unix ones.
    if !(pattern.starts_with('/') || pattern.starts_with("${") || is_windows_drive_path(pattern)) {
        return Err(PermissionError::ReadPatternNotAbsolute {
            index,
            pattern: pattern.to_string(),
        });
    }

    for segment in pattern.split('/') {
        if segment == ".." {
            return Err(PermissionError::ReadPatternTraversal {
                index,
                pattern: pattern.to_string(),
            });
        }
    }

    ParseTimeResolver
        .validate_variable_references(pattern)
        .map_err(|source| PermissionError::UnknownVariableInReadPattern { index, source })?;

    Ok(())
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
