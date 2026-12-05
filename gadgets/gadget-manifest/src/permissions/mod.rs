// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Permissions
//
// Plugins opt into host capabilities by declaring the
// relevant sub-table or array under `[permissions]`.
// Omitting a sub-table or array means the capability is
// denied. This mirrors the Android/iOS permission model:
// no capability is implicitly granted.
//
// Origins in `[permissions.http]` are normalized to
// `url::Origin::ascii_serialization()` form at parse time
// (see `validate_permissions`) so runtime checks are plain
// string equality — no re-parsing at call time — and
// variant spellings like `"https://example.com/"`,
// `"HTTPS://example.com"`, and `"https://example.com:443"`
// all map to the same canonical form `"https://example.com"`.
//
// `[[permissions.command]]` rules carry a binary name plus
// a per-position argv constraint vocabulary (literal, enum,
// glob, regex, path-under, any-string, rest). Argv
// constraints validate the *shape* of invocations; they do
// not constrain what a binary does once invoked. See ADR
// 0040 for the full trust-model rationale.
// =========================================================

use serde::{Deserialize, Serialize};

use super::error::PermissionError;

pub(super) mod opener;
pub use opener::OpenerPermissionsDef;

pub(super) mod http;
pub use http::HttpPermissionsDef;

pub(super) mod filesystem;
pub use filesystem::FsPermissionsDef;

pub(super) mod command;
pub use command::{ArgvConstraint, CommandPermissionDef};
pub use command::{is_opener_name, path_tokens};

/// `[permissions]` block.
///
/// A key this table, its sub-tables or a command rule does not know
/// refuses the manifest: a misspelt grant would otherwise read as not
/// granted, and the gadget would meet the refusal far from the typo.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionsDef {
    /// `[permissions.opener]` — URL-opening + path-handling
    /// capabilities.
    pub opener: Option<OpenerPermissionsDef>,
    /// `[permissions.http]` — HTTP fetch capability.
    pub http: Option<HttpPermissionsDef>,
    /// `[permissions.filesystem]` — read-only filesystem access
    /// via the `fs::read-file` / `file-exists` / `metadata` host
    /// imports.
    pub filesystem: Option<FsPermissionsDef>,
    /// `[[permissions.command]]` rules — process-execution
    /// capability with per-rule argv constraints. Empty
    /// vector when no rules are declared (deny by default).
    #[serde(default)]
    pub command: Vec<CommandPermissionDef>,
    /// `permissions.website-metadata` — read/write access to the
    /// host-managed website metadata cache. Boolean rather than a
    /// struct because there is no per-domain allowlist; the cache
    /// is shared host-wide and rate-limiting / disk-pressure
    /// concerns are absorbed by the cache layer itself.
    #[serde(default, rename = "website-metadata")]
    pub website_metadata: bool,
    /// `permissions.settings` — opt-in for the WIT settings
    /// interface.
    #[serde(default)]
    pub settings: bool,
    /// `permissions.frecency` — opt-in for the WIT frecency
    /// interface (reading frecency data at runtime).
    #[serde(default)]
    pub frecency: bool,
    /// `permissions.sql-storage` — opt-in for SQL storage
    /// capability. Requires `[storage.sql]` to also be present.
    #[serde(default, rename = "sql-storage")]
    pub sql_storage: bool,
    /// `permissions.clipboard` — opt-in for clipboard write.
    #[serde(default)]
    pub clipboard: bool,
    /// `permissions.icon-cache` — opt-in for icon cache access.
    #[serde(default, rename = "icon-cache")]
    pub icon_cache: bool,
    /// `permissions.path-resolver` — opt-in for runtime path
    /// resolution via the `paths::resolve` WIT import.
    #[serde(default, rename = "path-resolver")]
    pub path_resolver: bool,
    /// `permissions.inline-view` — the gadget may answer a search with
    /// an inline view above the results, without the user naming it.
    #[serde(default, rename = "inline-view")]
    pub inline_view: bool,
}

// =========================================================
// Dispatcher
// =========================================================

/// Validate and normalize `[permissions]` at manifest parse time.
///
/// HTTP origins are normalized to `ascii_serialization()` form so
/// runtime checks can use plain string equality — no re-parsing.
///
/// Rejects:
/// - `[permissions.opener]` declared without granting any
///   capability (no schemes, both booleans `false`).
/// - `[permissions.http]` with an empty `origins` list.
/// - Any `origins` entry that is not a parseable URL (and not `"*"`).
/// - `[[permissions.command]]` rules whose binary is empty,
///   contains a NUL byte, or whose argv constraints fail
///   shape validation (bad regex, empty enum/glob/path-under,
///   nested `rest`, unknown variable references).
pub(super) fn validate_permissions(
    permissions: PermissionsDef,
) -> Result<PermissionsDef, PermissionError> {
    let opener = permissions.opener.map(|o| o.validate()).transpose()?;

    let http = permissions.http.map(|h| h.validate()).transpose()?;

    let filesystem = permissions.filesystem.map(|f| f.validate()).transpose()?;

    command::validate_rules(&permissions.command)?;

    Ok(PermissionsDef {
        opener,
        http,
        filesystem,
        command: permissions.command,
        website_metadata: permissions.website_metadata,
        settings: permissions.settings,
        frecency: permissions.frecency,
        sql_storage: permissions.sql_storage,
        clipboard: permissions.clipboard,
        icon_cache: permissions.icon_cache,
        path_resolver: permissions.path_resolver,
        inline_view: permissions.inline_view,
    })
}

#[cfg(test)]
mod tests {
    use crate::Manifest;
    use crate::test_helpers::minimal;

    // =====================================================
    // Permissions: happy paths
    // =====================================================

    #[test]
    fn accept_manifest_without_permissions_section() {
        let m = Manifest::parse(&minimal("")).expect("should parse");
        assert!(m.permissions.is_none());
    }

    #[test]
    fn the_inline_view_permission_is_a_flag_that_defaults_to_off() {
        let off = Manifest::parse(&minimal("[permissions]")).expect("should parse");
        assert!(!off.permissions.expect("permissions").inline_view);
        let on = Manifest::parse(&minimal(
            r#"[permissions]
               inline-view = true"#,
        ))
        .expect("should parse");
        assert!(on.permissions.expect("permissions").inline_view);
        let explicit_off = Manifest::parse(&minimal(
            r#"[permissions]
               inline-view = false"#,
        ))
        .expect("should parse");
        assert!(!explicit_off.permissions.expect("permissions").inline_view);
    }

    #[test]
    fn the_inline_view_permission_takes_a_boolean_only() {
        let result = Manifest::parse(&minimal(
            r#"[permissions]
               inline-view = "yes""#,
        ));
        assert!(result.is_err(), "a text value is not a flag");
    }

    #[test]
    fn accept_permissions_section_with_no_sub_tables() {
        let m = Manifest::parse(&minimal("[permissions]")).expect("should parse");
        let p = m.permissions.expect("permissions present");
        assert!(p.opener.is_none());
        assert!(p.http.is_none());
    }

    #[test]
    fn accept_opener_permission_with_schemes() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.opener]
               schemes = ["https", "http"]"#,
        ))
        .expect("should parse");
        let schemes = m
            .permissions
            .expect("permissions")
            .opener
            .expect("opener")
            .schemes;
        assert_eq!(schemes, vec!["https", "http"]);
    }

    #[test]
    fn accept_http_permission_with_specific_origin() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["https://api.example.com"]"#,
        ))
        .expect("should parse");
        let origins = m
            .permissions
            .expect("permissions")
            .http
            .expect("http")
            .origins;
        assert_eq!(origins, vec!["https://api.example.com"]);
    }

    #[test]
    fn accept_http_permission_with_wildcard() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["*"]"#,
        ))
        .expect("should parse");
        let origins = m
            .permissions
            .expect("permissions")
            .http
            .expect("http")
            .origins;
        assert_eq!(origins, vec!["*"]);
    }

    #[test]
    fn accept_opener_and_http_permissions_together() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.opener]
               schemes = ["https"]
               [permissions.http]
               origins = ["https://api.example.com"]"#,
        ))
        .expect("should parse");
        let p = m.permissions.expect("permissions");
        assert!(p.opener.is_some());
        assert!(p.http.is_some());
    }

    // =====================================================
    // Permissions: validation errors
    // =====================================================

    #[test]
    fn reject_opener_permission_with_no_capabilities_granted() {
        let err = Manifest::parse(&minimal(
            r#"[permissions.opener]
               schemes = []"#,
        ))
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("permissions.opener") && msg.contains("capability"),
            "error should mention permissions.opener and capability granting: {msg}"
        );
    }

    #[test]
    fn accept_opener_with_only_open_path() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.opener]
               open-path = true"#,
        ))
        .expect("should parse");
        let opener = m.permissions.unwrap().opener.unwrap();
        assert!(opener.schemes.is_empty());
        assert!(opener.open_path);
        assert!(!opener.reveal_path);
    }

    #[test]
    fn accept_opener_with_only_reveal_path() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.opener]
               reveal-path = true"#,
        ))
        .expect("should parse");
        let opener = m.permissions.unwrap().opener.unwrap();
        assert!(opener.reveal_path);
    }

    // =====================================================
    // Permissions: website-metadata flag
    // =====================================================

    #[test]
    fn website_metadata_perm_absent_when_no_permissions_section() {
        let m = Manifest::parse(&minimal("")).expect("parses");
        // No `[permissions]` section → `permissions` is `None`.
        assert!(m.permissions.is_none());
    }

    #[test]
    fn website_metadata_perm_defaults_to_false_when_other_perms_present() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["*"]"#,
        ))
        .expect("parses");
        let perms = m.permissions.expect("permissions section present");
        assert!(!perms.website_metadata);
    }

    #[test]
    fn website_metadata_perm_true_when_set() {
        let m = Manifest::parse(&minimal(
            r#"[permissions]
               website-metadata = true"#,
        ))
        .expect("parses");
        let perms = m.permissions.expect("permissions section present");
        assert!(perms.website_metadata);
    }

    #[test]
    fn website_metadata_perm_explicit_false() {
        let m = Manifest::parse(&minimal(
            r#"[permissions]
               website-metadata = false"#,
        ))
        .expect("parses");
        let perms = m.permissions.expect("permissions section present");
        assert!(!perms.website_metadata);
    }

    #[test]
    fn website_metadata_perm_rejects_non_bool() {
        let err = Manifest::parse(&minimal(
            r#"[permissions]
               website-metadata = "yes""#,
        ))
        .unwrap_err();
        // Confirm parsing fails on a type mismatch rather than
        // silently coercing the string to a bool.
        let msg = crate::chain::Chain(&err).to_string();
        assert!(
            msg.contains("website-metadata") || msg.contains("bool") || msg.contains("type"),
            "expected type error for non-bool flag, got: {msg}"
        );
    }

    #[test]
    fn website_metadata_perm_coexists_with_http_and_command() {
        let m = Manifest::parse(&minimal(
            r#"[permissions]
               website-metadata = true

               [permissions.http]
               origins = ["https://api.example.com"]

               [[permissions.command]]
               binary = "git""#,
        ))
        .expect("parses");
        let perms = m.permissions.expect("permissions section present");
        assert!(perms.website_metadata);
        assert!(perms.http.is_some());
        assert_eq!(perms.command.len(), 1);
    }

    // =====================================================
    // Permissions: unknown keys
    // =====================================================

    /// A misspelt key would otherwise read as a permission not granted, and
    /// the gadget would meet the refusal far from the typo. Each case is
    /// refused on its own, naming the key.
    #[test]
    fn an_unknown_key_in_a_permission_table_refuses_the_manifest() {
        let accepted = [
            ("[permissions]\nsql_storage = true", "sql_storage"),
            ("[permissions]\nclipbaord = true", "clipbaord"),
            (
                "[permissions.htpp]\norigins = [\"https://example.com\"]",
                "htpp",
            ),
            (
                "[permissions.opener]\nschemes = [\"https\"]\nopen_path = true",
                "open_path",
            ),
            (
                "[permissions.http]\norigins = [\"https://example.com\"]\norigin = []",
                "origin",
            ),
            (
                "[permissions.filesystem]\nread = [\"/etc/hosts\"]\nwrite = [\"/tmp/x\"]",
                "write",
            ),
            (
                "[[permissions.command]]\nbinary = \"ls\"\ntimeout-ms = 1",
                "timeout-ms",
            ),
        ]
        .into_iter()
        .filter_map(|(extra, key)| match Manifest::parse(&minimal(extra)) {
            Ok(_) => Some(format!("{extra}: parses")),
            Err(error) => {
                let text = crate::chain::Chain(&error).to_string();
                (!text.contains(&format!("unknown field `{key}`")))
                    .then(|| format!("{extra}: {text}"))
            }
        })
        .collect::<Vec<_>>();
        assert!(accepted.is_empty(), "{accepted:#?}");
    }
}
