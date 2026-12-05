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
pub(crate) use torchsnap_gadget_manifest::tasks;
pub use torchsnap_gadget_manifest::{
    ArgvConstraint, CommandPermissionDef, ConstraintSite, GadgetIcon, GadgetId, GadgetIdError,
    GadgetMeta, Manifest, ManifestError, ManifestPath, PermissionError, PermissionsDef,
    ShortcutDef, StorageDef, TaskDef, ValueSpot, api, validate_gadget_id,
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
mod tests {
    use super::test_helpers::minimal;
    use super::*;

    // =====================================================
    // Permissions: sql-storage needs [storage.sql]
    // =====================================================

    #[test]
    fn reject_sql_storage_permission_without_storage_sql() {
        for extra in [
            "[permissions]\nsql-storage = true",
            "[permissions]\nsql-storage = true\n[storage]",
        ] {
            let err = Manifest::parse(&minimal(extra)).expect_err(extra);
            let msg = err.to_string();
            assert!(msg.contains("sql-storage"), "{extra}: {msg}");
            assert!(msg.contains("[storage.sql]"), "{extra}: {msg}");
        }
    }

    // Without the permission the host provisions no database, so the
    // table would declare storage the gadget never gets.
    #[test]
    fn reject_storage_sql_without_sql_storage_permission() {
        for extra in [
            "[storage.sql]\nmigrations = [\"migrations/001.sql\"]",
            "[permissions]\nsql-storage = false\n[storage.sql]\nmigrations = []",
            "[permissions]\nsettings = true\n[storage.sql]\nmigrations = []",
        ] {
            let err = Manifest::parse(&minimal(extra)).expect_err(extra);
            let msg = err.to_string();
            assert!(msg.contains("sql-storage"), "{extra}: {msg}");
            assert!(msg.contains("[storage.sql]"), "{extra}: {msg}");
        }
    }

    #[test]
    fn accept_empty_storage_table_without_sql_storage_permission() {
        let m = Manifest::parse(&minimal("[storage]")).expect("should parse");
        assert!(m.storage.expect("storage").sql.is_none());
    }

    #[test]
    fn accept_sql_storage_permission_with_storage_sql() {
        let m = Manifest::parse(&minimal(
            "[permissions]\nsql-storage = true\n[storage.sql]\nmigrations = [\"migrations/001.sql\"]",
        ))
        .expect("should parse");
        assert!(m.permissions.expect("permissions").sql_storage);
        assert!(m.storage.and_then(|s| s.sql).is_some());
    }

    // =====================================================
    // `[gadget] api`
    // =====================================================

    #[test]
    fn api_is_optional() {
        let m = Manifest::parse(&minimal("")).expect("should parse");
        assert_eq!(m.gadget.api, None);
        assert_eq!(m.check_gadget_api(), Ok(()));
    }

    #[test]
    fn api_of_the_host_passes_the_check() {
        let track = api::GADGET_PACKAGE_API.track();
        let m = Manifest::parse(&minimal(&format!("api = \"{track}\""))).expect("should parse");
        assert_eq!(m.gadget.api.as_deref(), Some(track.as_str()));
        assert_eq!(m.check_gadget_api(), Ok(()));
    }

    #[test]
    fn another_api_parses_and_fails_the_check_with_a_readable_message() {
        let m = Manifest::parse(&minimal("api = \"0.2\"")).expect("should parse");
        let mismatch = m.check_gadget_api().expect_err("0.2 is not the host's");
        assert_eq!(
            mismatch.to_string(),
            format!(
                "built for gadget API 0.2, this Torchsnap needs {}, rebuild the gadget against the current SDK",
                api::GADGET_PACKAGE_API.track()
            )
        );
    }

    #[test]
    fn api_that_is_no_major_dot_minor_is_rejected_at_parse() {
        for api in ["\"0.3.0\"", "\"three\"", "\"\"", "3"] {
            let err = Manifest::parse(&minimal(&format!("api = {api}"))).expect_err(api);
            assert!(
                crate::error::Chain(&err).to_string().contains("api"),
                "{api}: {err:#}"
            );
        }
    }

    #[test]
    fn api_is_not_written_into_the_json_without_a_value() {
        let m = Manifest::parse(&minimal("")).expect("should parse");
        let json = serde_json::to_value(&m.gadget).expect("serializes");
        assert!(json.get("api").is_none(), "{json}");
        let m = Manifest::parse(&minimal("api = \"0.3\"")).expect("should parse");
        let json = serde_json::to_value(&m.gadget).expect("serializes");
        assert_eq!(json["api"], "0.3");
    }

    // =====================================================
    // Manifest: happy paths
    // =====================================================

    #[test]
    fn parse_minimal_manifest() {
        let m = Manifest::parse(&minimal("")).expect("should parse");
        assert_eq!(m.gadget.id.as_str(), "test-gadget");
        assert_eq!(m.gadget.name, "Test Gadget");
        assert_eq!(m.gadget.description, "A test gadget");
        assert_eq!(m.gadget.version, "0.1.0");
        assert_eq!(m.gadget.wasm, "test.wasm");
        assert!(matches!(m.gadget.icon, GadgetIcon::HeroIcon(ref n) if n == "beaker"));
        assert!(m.settings.is_empty());
        assert!(m.shortcuts.is_empty());
    }

    #[test]
    fn parse_full_manifest() {
        let toml = r#"
            [gadget]
            id = "clipboard-manager"
            name = "Clipboard Manager"
            description = "Clipboard history with search and paste"
            version = "2.3.1"
            wasm = "clipboard_manager.wasm"
            icon = "heroicons:clipboard-document-list"

            [settings]
            retentionDays = 90
            bringToFrontOnPaste = true

            [shortcuts]
            open-clipboard = { label = "Open Clipboard History", default = "CmdOrCtrl+Shift+V" }
        "#;

        let m = Manifest::parse(toml).expect("should parse");
        assert_eq!(m.gadget.id.as_str(), "clipboard-manager");
        assert_eq!(m.gadget.version, "2.3.1");

        assert_eq!(
            m.settings.get("retentionDays").and_then(|v| v.as_integer()),
            Some(90)
        );
        assert_eq!(
            m.settings
                .get("bringToFrontOnPaste")
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        let shortcut = m.shortcuts.get("open-clipboard").expect("shortcut exists");
        assert_eq!(shortcut.label, "Open Clipboard History");
        assert_eq!(shortcut.default, "CmdOrCtrl+Shift+V");
    }

    // =====================================================
    // Gadget ID validation
    // =====================================================

    #[test]
    fn accept_valid_gadget_ids() {
        let valid = [
            "a",
            "hello-world",
            "my-gadget-2",
            "x1",
            "abc",
            "a-b-c-d",
            "gadget123",
        ];
        for id in valid {
            assert!(validate_gadget_id(id).is_ok(), "should accept `{id}`");
        }
    }

    #[test]
    fn reject_empty_gadget_id() {
        let err = validate_gadget_id("").unwrap_err().to_string();
        assert!(err.contains("empty"), "error: {err}");
    }

    #[test]
    fn reject_leading_hyphen() {
        let err = validate_gadget_id("-leading").unwrap_err().to_string();
        assert!(err.contains("start or end with a hyphen"), "error: {err}");
    }

    #[test]
    fn reject_trailing_hyphen() {
        let err = validate_gadget_id("trailing-").unwrap_err().to_string();
        assert!(err.contains("start or end with a hyphen"), "error: {err}");
    }

    #[test]
    fn reject_uppercase_in_gadget_id() {
        let err = validate_gadget_id("Upper").unwrap_err().to_string();
        assert!(err.contains("invalid character"), "error: {err}");
    }

    #[test]
    fn reject_underscore_in_gadget_id() {
        let err = validate_gadget_id("under_score").unwrap_err().to_string();
        assert!(err.contains("invalid character"), "error: {err}");
    }

    #[test]
    fn reject_spaces_in_gadget_id() {
        let err = validate_gadget_id("has space").unwrap_err().to_string();
        assert!(err.contains("invalid character"), "error: {err}");
    }

    #[test]
    fn reject_dots_in_gadget_id() {
        let err = validate_gadget_id("my.gadget").unwrap_err().to_string();
        assert!(err.contains("invalid character"), "error: {err}");
    }

    #[test]
    fn reject_unicode_in_gadget_id() {
        let err = validate_gadget_id("plügin").unwrap_err().to_string();
        assert!(err.contains("invalid character"), "error: {err}");
    }

    #[test]
    fn gadget_id_display_and_as_str() {
        let toml = minimal("");
        let m = Manifest::parse(&toml).expect("should parse");
        assert_eq!(m.gadget.id.as_str(), "test-gadget");
        assert_eq!(m.gadget.id.to_string(), "test-gadget");
    }

    #[test]
    fn gadget_id_equality() {
        let toml = minimal("");
        let m1 = Manifest::parse(&toml).expect("parse 1");
        let m2 = Manifest::parse(&toml).expect("parse 2");
        assert_eq!(m1.gadget.id, m2.gadget.id);
    }

    // =====================================================
    // Icon parsing
    // =====================================================

    #[test]
    fn parse_heroicon() {
        let toml = minimal("");
        let m = Manifest::parse(&toml).expect("should parse");
        match &m.gadget.icon {
            GadgetIcon::HeroIcon(name) => assert_eq!(name, "beaker"),
            GadgetIcon::Asset(p) => panic!("expected HeroIcon, got Asset({p})"),
        }
    }

    #[test]
    fn parse_asset_icon_simple_path() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "assets/icon.webp"
        "#;
        let m = Manifest::parse(toml).expect("should parse");
        match &m.gadget.icon {
            GadgetIcon::Asset(path) => assert_eq!(path, "assets/icon.webp"),
            GadgetIcon::HeroIcon(n) => panic!("expected Asset, got HeroIcon({n})"),
        }
    }

    #[test]
    fn parse_asset_icon_bare_filename() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "icon.webp"
        "#;
        let m = Manifest::parse(toml).expect("should parse");
        assert!(matches!(&m.gadget.icon, GadgetIcon::Asset(p) if p == "icon.webp"));
    }

    #[test]
    fn reject_heroicons_prefix_without_name() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:"
        "#;
        let err = Manifest::parse(toml).unwrap_err();
        assert!(
            crate::error::Chain(&err).to_string().contains("icon name"),
            "error should mention missing icon name: {err}"
        );
    }

    // =====================================================
    // Prefixes
    // =====================================================

    #[test]
    fn a_manifest_with_prefixes_is_refused_naming_the_gadget_trait() {
        for prefixes in [r#"[":"]"#, "[]"] {
            let error = Manifest::parse(&minimal(&format!("prefixes = {prefixes}")))
                .expect_err("the prefixes come from the gadget's code");
            assert!(
                error.to_string().contains("Gadget::PREFIXES"),
                "{prefixes}: {error}"
            );
        }
    }

    // =====================================================
    // Settings defaults
    // =====================================================

    #[test]
    fn settings_default_to_empty() {
        let m = Manifest::parse(&minimal("")).expect("should parse");
        assert!(m.settings.is_empty());
    }

    #[test]
    fn parse_settings_with_mixed_types() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"

            [settings]
            enabled = true
            maxItems = 100
            ratio = 0.5
            label = "hello"
        "#;

        let m = Manifest::parse(toml).expect("should parse");
        assert_eq!(
            m.settings.get("enabled").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            m.settings.get("maxItems").and_then(|v| v.as_integer()),
            Some(100)
        );
        assert_eq!(
            m.settings.get("ratio").and_then(|v| v.as_float()),
            Some(0.5)
        );
        assert_eq!(
            m.settings.get("label").and_then(|v| v.as_str()),
            Some("hello")
        );
    }

    // =====================================================
    // Shortcuts
    // =====================================================

    #[test]
    fn shortcuts_default_to_empty() {
        let m = Manifest::parse(&minimal("")).expect("should parse");
        assert!(m.shortcuts.is_empty());
    }

    #[test]
    fn parse_multiple_shortcuts() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"

            [shortcuts]
            open-history = { label = "Open History", default = "CmdOrCtrl+Shift+V" }
            toggle-mode = { label = "Toggle Mode", default = "CmdOrCtrl+Shift+M" }
        "#;

        let m = Manifest::parse(toml).expect("should parse");
        assert_eq!(m.shortcuts.len(), 2);

        let open = m.shortcuts.get("open-history").expect("open-history");
        assert_eq!(open.label, "Open History");
        assert_eq!(open.default, "CmdOrCtrl+Shift+V");

        let toggle = m.shortcuts.get("toggle-mode").expect("toggle-mode");
        assert_eq!(toggle.label, "Toggle Mode");
        assert_eq!(toggle.default, "CmdOrCtrl+Shift+M");
    }

    // =====================================================
    // Required field enforcement
    // =====================================================

    #[test]
    fn reject_missing_id() {
        let toml = r#"
            [gadget]
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    #[test]
    fn reject_missing_name() {
        let toml = r#"
            [gadget]
            id = "test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    #[test]
    fn reject_missing_description() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    #[test]
    fn reject_missing_version() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            wasm = "test.wasm"
            icon = "heroicons:beaker"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    #[test]
    fn reject_missing_wasm() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            icon = "heroicons:beaker"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    #[test]
    fn reject_missing_icon() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    #[test]
    fn reject_missing_gadget_section() {
        let toml = r#"
            [settings]
            key = "value"
        "#;
        assert!(Manifest::parse(toml).is_err());
    }

    // =====================================================
    // Malformed TOML
    // =====================================================

    #[test]
    fn reject_completely_invalid_toml() {
        assert!(Manifest::parse("not valid toml [[[").is_err());
    }

    #[test]
    fn reject_empty_input() {
        assert!(Manifest::parse("").is_err());
    }

    // =====================================================
    // Unknown fields are ignored (forward compatibility)
    // =====================================================

    #[test]
    fn ignore_unknown_fields_in_gadget_section() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"
            author = "Unknown Author"
            license = "MIT"
        "#;
        // Unknown keys do not refuse the manifest; the host warns about
        // each in the gadget's console.
        let manifest = Manifest::parse(toml).expect("should parse despite unknown fields");
        assert_eq!(manifest.unknown_keys, ["gadget.author", "gadget.license"]);
    }

    /// Gadget views are out of scope (ADR 78), but a manifest written
    /// for them still loads: the host reads none of the `frontend`
    /// tables.
    #[test]
    fn frontend_tables_parse_and_are_ignored() {
        let toml = r#"
            [gadget]
            id = "test"
            name = "Test"
            description = "Test"
            version = "0.1.0"
            wasm = "test.wasm"
            icon = "heroicons:beaker"

            [frontend]
            launcher-bundle = "../outside/launcher.js"
            settings-bundle = "frontend/dist/settings.js"

            [frontend.views]
            history = "HistoryView"

            [frontend.inline-views]
            result = "ResultInline"

            [frontend.settings]
            component = "Settings"
        "#;
        let manifest = Manifest::parse(toml).expect("a manifest with frontend tables parses");
        assert_eq!(manifest.gadget.id.as_str(), "test");
        assert_eq!(manifest.unknown_keys, ["frontend"]);
    }

    // =====================================================
    // Every gadget in the repository parses
    // =====================================================

    /// A gadget that runs `/bin/echo` with one argument and `/bin/sh -c
    /// <script>`.
    const COMMAND_RULES_MANIFEST: &str = r#"
[gadget]
id = "command-rules"
name = "Command Rules"
description = "Test-only manifest with two command rules"
version = "0.0.0"
wasm = "command_rules.wasm"
icon = "heroicons:beaker"

[[permissions.command]]
binary = "/bin/echo"
argv = [{ kind = "any-string" }]

[[permissions.command]]
binary = "/bin/sh"
argv = [
    { kind = "literal", value = "-c" },
    { kind = "any-string" },
]
"#;

    /// The gadgets under `gadgets/` are what real manifests look like; a
    /// hand-written manifest with two command rules stands in for the
    /// command rules no bundled gadget declares.
    #[test]
    fn every_gadget_manifest_parses() {
        let manifests = [
            (
                "awake",
                include_str!("../../../../../gadgets/awake/manifest.toml"),
            ),
            (
                "bangs",
                include_str!("../../../../../gadgets/bangs/manifest.toml"),
            ),
            (
                "calculator",
                include_str!("../../../../../gadgets/calculator/manifest.toml"),
            ),
            (
                "emoji-picker",
                include_str!("../../../../../gadgets/emoji-picker/manifest.toml"),
            ),
            (
                "hello-world",
                include_str!("../../../../../gadgets/hello-world/manifest.toml"),
            ),
            (
                "open-url",
                include_str!("../../../../../gadgets/open-url/manifest.toml"),
            ),
            (
                "template",
                include_str!("../../../../../gadgets/template/manifest.toml"),
            ),
            (
                "zerotier",
                include_str!("../../../../../gadgets/zerotier/manifest.toml"),
            ),
            ("command rules", COMMAND_RULES_MANIFEST),
        ];
        for (name, source) in manifests {
            if let Err(e) = Manifest::parse(source) {
                panic!("manifest of `{name}` no longer parses: {e:#}");
            }
        }
    }

    /// Authors copy the template, so it shows a settings page with a
    /// stored value of each kind and a block its gadget code answers.
    #[test]
    fn the_template_shows_a_settings_page() {
        let manifest = Manifest::parse(include_str!(
            "../../../../../gadgets/template/manifest.toml"
        ))
        .expect("the template's manifest parses");
        let page = manifest
            .settings_page
            .expect("the template declares a settings page");
        let items: Vec<(&str, Option<&str>)> = page
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .map(|item| (item.type_name(), item.key()))
            .collect();
        assert_eq!(
            items,
            [
                ("text", Some("greeting")),
                ("toggle", Some("verbose")),
                ("stats", None),
            ]
        );
    }

    /// The gadgets in the repository are what authors copy, so none of
    /// them shows the `frontend` tables or folder of the React views
    /// (ADR 78).
    #[test]
    fn no_gadget_in_the_repository_has_a_frontend() {
        let gadgets_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets");
        let mut checked = 0;
        for entry in std::fs::read_dir(&gadgets_dir).expect("gadgets dir is readable") {
            let dir = entry.expect("dir entry is readable").path();
            let manifest_path = dir.join("manifest.toml");
            if !manifest_path.is_file() {
                continue;
            }
            let id = dir.file_name().expect("dir has a name").to_string_lossy();
            let source = std::fs::read_to_string(&manifest_path).expect("manifest is readable");
            let table: toml::Table = toml::from_str(&source).expect("manifest is TOML");
            assert!(
                !table.contains_key("frontend"),
                "gadget `{id}` has a `[frontend]` table"
            );
            assert!(
                !dir.join("frontend").exists(),
                "gadget `{id}` has a `frontend/` folder"
            );
            checked += 1;
        }
        assert!(checked >= 8, "found only {checked} gadget manifests");
    }

    // =====================================================
    // Every gadget declares the permissions its code uses
    // =====================================================

    /// Concatenate the Rust source of a gadget, leaving out comment
    /// lines, so a snippet shown only in a comment does not count as
    /// use.
    fn gadget_code(dir: &std::path::Path) -> String {
        let mut code = String::new();
        for entry in std::fs::read_dir(dir).expect("gadget source dir is readable") {
            let path = entry.expect("dir entry is readable").path();
            if path.is_dir() {
                code.push_str(&gadget_code(&path));
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).expect("source is readable");
                for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                    code.push_str(line);
                    code.push('\n');
                }
            }
        }
        code
    }

    /// The host refuses to enable a gadget whose component imports an
    /// interface its manifest does not declare. The template is what
    /// authors copy, so a mismatch there ships to every new gadget.
    /// This checks the interfaces whose SDK module name appears in a
    /// gadget's code against the manifest, without needing a built
    /// component. `website_metadata` is left out because the template
    /// carries it as unused example code.
    #[test]
    fn every_gadget_declares_the_permissions_its_code_uses() {
        let gadgets_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets");
        let mut checked = 0;
        for entry in std::fs::read_dir(&gadgets_dir).expect("gadgets dir is readable") {
            let dir = entry.expect("dir entry is readable").path();
            let manifest_path = dir.join("manifest.toml");
            if !manifest_path.is_file() {
                continue;
            }
            let id = dir.file_name().expect("dir has a name").to_string_lossy();
            let source = std::fs::read_to_string(&manifest_path).expect("manifest is readable");
            let manifest = Manifest::parse(&source).expect("manifest parses");
            let granted =
                |f: fn(&PermissionsDef) -> bool| manifest.permissions.as_ref().is_some_and(f);

            let code = gadget_code(&dir.join("src"));
            let uses = |module: &str| {
                let needle = format!("{module}::");
                code.match_indices(&needle).any(|(at, _)| {
                    !code[..at]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_')
                })
            };

            let declared: [(&str, bool); 9] = [
                ("opener", granted(|p| p.opener.is_some())),
                ("http", granted(|p| p.http.is_some())),
                ("filesystem", granted(|p| p.filesystem.is_some())),
                ("command", granted(|p| !p.command.is_empty())),
                ("clipboard", granted(|p| p.clipboard)),
                ("frecency", granted(|p| p.frecency)),
                ("settings", granted(|p| p.settings)),
                ("sql_storage", granted(|p| p.sql_storage)),
                ("path_resolver", granted(|p| p.path_resolver)),
            ];
            for (module, has_permission) in declared {
                assert!(
                    has_permission || !uses(module),
                    "gadget `{id}` calls `{module}::` but its manifest does not declare the permission",
                );
            }
            checked += 1;
        }
        assert!(checked >= 8, "found only {checked} gadget manifests");
    }
}
