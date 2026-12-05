// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::error::{ManifestError, ManifestPath};
use super::{GadgetIcon, Manifest};
use crate::wasm::source::validate_gadget_path;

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
    let invalid = |field: ManifestPath| {
        move |source: anyhow::Error| ManifestError::InvalidPath {
            field,
            source: source.into(),
        }
    };
    validate_gadget_path(&manifest.gadget.wasm).map_err(invalid(ManifestPath::GadgetWasm))?;

    if let GadgetIcon::Asset(ref path) = manifest.gadget.icon {
        validate_gadget_path(path).map_err(invalid(ManifestPath::GadgetIcon))?;
    }

    if let Some(ref storage) = manifest.storage
        && let Some(ref sql) = storage.sql
    {
        for path in &sql.migrations {
            validate_gadget_path(path)
                .map_err(invalid(ManifestPath::SqlMigration(path.clone())))?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::wasm::manifest::Manifest;

    // =====================================================
    // Manifest path guard
    //
    // Every path-like field routes through
    // `validate_gadget_path`. These tests cover both the
    // per-field plumbing (did the parser call the guard on
    // THIS field?) and one happy-path full-manifest case so
    // regressions that skip the validator wholesale are
    // caught.
    // =====================================================

    /// Regression guard: a manifest that uses traversal in
    /// `gadget.wasm` must fail parsing. Failing silently
    /// would let a crafted gadget have the host `read_file`
    /// an arbitrary file as "the WASM component".
    #[test]
    fn reject_gadget_wasm_with_traversal() {
        let toml = r#"
            [gadget]
            id = "bad"
            name = "Bad"
            description = "Bad"
            version = "0.1.0"
            wasm = "../../etc/passwd"
            icon = "heroicons:beaker"
        "#;
        let err = Manifest::parse(toml).unwrap_err();
        assert!(
            crate::error::Chain(&err)
                .to_string()
                .contains("gadget.wasm"),
            "{err}"
        );
        assert!(
            crate::error::Chain(&err).to_string().contains("escapes"),
            "{err}"
        );
    }

    /// Absolute paths in `gadget.wasm` are equally dangerous
    /// and must fail.
    #[test]
    fn reject_gadget_wasm_absolute_path() {
        let toml = r#"
            [gadget]
            id = "bad"
            name = "Bad"
            description = "Bad"
            version = "0.1.0"
            wasm = "/etc/passwd"
            icon = "heroicons:beaker"
        "#;
        let err = Manifest::parse(toml).unwrap_err();
        assert!(
            crate::error::Chain(&err)
                .to_string()
                .contains("gadget.wasm"),
            "{err}"
        );
    }

    /// The asset-icon path is also user-controlled and reaches
    /// `read_file` when the launcher renders an icon.
    #[test]
    fn reject_icon_asset_with_traversal() {
        let toml = r#"
            [gadget]
            id = "bad"
            name = "Bad"
            description = "Bad"
            version = "0.1.0"
            wasm = "ok.wasm"
            icon = "../../.ssh/id_rsa"
        "#;
        let err = Manifest::parse(toml).unwrap_err();
        assert!(
            crate::error::Chain(&err)
                .to_string()
                .contains("gadget.icon"),
            "{err}"
        );
    }

    /// `heroicons:beaker` is not a path — the guard must
    /// leave HeroIcon references alone. Rejecting them would
    /// break every real-world gadget.
    #[test]
    fn accept_heroicon_icon_reference() {
        let toml = r#"
            [gadget]
            id = "ok"
            name = "Ok"
            description = "Ok"
            version = "0.1.0"
            wasm = "ok.wasm"
            icon = "heroicons:beaker"
        "#;
        Manifest::parse(toml).expect("HeroIcon references must pass the path guard");
    }

    #[test]
    fn reject_sql_migration_with_traversal() {
        let toml = r#"
            [gadget]
            id = "bad"
            name = "Bad"
            description = "Bad"
            version = "0.1.0"
            wasm = "ok.wasm"
            icon = "heroicons:beaker"

            [storage.sql]
            migrations = ["migrations/001_init.sql", "../secret.sql"]
        "#;
        let err = Manifest::parse(toml).unwrap_err();
        assert!(
            crate::error::Chain(&err).to_string().contains("migrations"),
            "{err}"
        );
        assert!(
            crate::error::Chain(&err).to_string().contains("secret.sql"),
            "{err}"
        );
    }

    /// Happy-path sanity: every path-looking field at once
    /// passes when all values are legitimate.
    #[test]
    fn accept_full_manifest_with_every_path_field_valid() {
        let toml = r#"
            [gadget]
            id = "ok"
            name = "Ok"
            description = "Ok"
            version = "0.1.0"
            wasm = "ok.wasm"
            icon = "assets/icon.webp"

            [permissions]
            sql-storage = true

            [storage.sql]
            migrations = ["migrations/001_init.sql", "migrations/002_tweak.sql"]
        "#;
        Manifest::parse(toml).expect("fully valid manifest must parse");
    }
}
