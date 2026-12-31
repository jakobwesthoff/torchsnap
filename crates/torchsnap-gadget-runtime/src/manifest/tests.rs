// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_manifest::{GadgetIcon, Manifest, PermissionsDef, api, validate_gadget_id};
use torchsnap_gadget_services::gadget_source::test_helpers::minimal;

// =====================================================
// Permissions: `[storage.sql]` is the grant of the database
// =====================================================

#[test]
fn the_sql_storage_permission_key_is_refused() {
    for extra in [
        "[permissions]\nsql-storage = true",
        "[permissions]\nsql-storage = false\n[storage.sql]\nmigrations = []",
        "[permissions]\nsettings = true\n[storage.sql]\nmigrations = []",
    ] {
        let err = Manifest::parse(&minimal(extra)).expect_err(extra);
        let msg = torchsnap_gadget_manifest::chain::Chain(&err).to_string();
        assert!(msg.contains("unknown field"), "{extra}: {msg}");
    }
}

#[test]
fn accept_empty_storage_table_without_a_sql_table() {
    let m = Manifest::parse(&minimal("[storage]")).expect("should parse");
    assert!(m.storage.expect("storage").sql.is_none());
}

#[test]
fn accept_storage_sql_without_a_permissions_table() {
    let m = Manifest::parse(&minimal(
        "[storage.sql]\nmigrations = [\"migrations/001.sql\"]",
    ))
    .expect("should parse");
    assert!(m.permissions.is_none());
    assert!(m.storage.and_then(|s| s.sql).is_some());
}

// =====================================================
// `[gadget] api`
// =====================================================

#[test]
fn api_is_required() {
    let without_api = minimal("").replace("api = ", "# api = ");
    Manifest::parse(&without_api).expect_err("a manifest must declare `api`");
}

#[test]
fn api_of_the_host_passes_the_check() {
    let track = api::GADGET_PACKAGE_API.track();
    let m = Manifest::parse(&minimal(&format!("api = \"{track}\""))).expect("should parse");
    assert_eq!(m.gadget.api, track);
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
            torchsnap_base::error::Chain(&err)
                .to_string()
                .contains("api"),
            "{api}: {err:#}"
        );
    }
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
    assert!(matches!(m.gadget.icon, GadgetIcon::Hero(ref n) if n == "beaker"));
    assert!(m.settings.is_empty());
    assert!(m.shortcuts.is_empty());
}

#[test]
fn parse_full_manifest() {
    let toml = r#"
            [gadget]
            id = "app-torchsnap-clipboard-manager"
            name = "Clipboard Manager"
            description = "Clipboard history with search and paste"
            version = "2.3.1"
            wasm = "clipboard_manager.wasm"
            icon = "heroicons:clipboard-document-list"
            api = "0.19"

            [settings]
            retention_days = 90
            bring_to_front_on_paste = true

            [shortcuts]
            open-clipboard = { label = "Open Clipboard History", default = "CmdOrCtrl+Shift+V" }
        "#;

    let m = Manifest::parse(toml).expect("should parse");
    assert_eq!(m.gadget.id.as_str(), "app-torchsnap-clipboard-manager");
    assert_eq!(m.gadget.version, "2.3.1");

    assert_eq!(
        m.settings
            .get("retention_days")
            .and_then(|v| v.as_integer()),
        Some(90)
    );
    assert_eq!(
        m.settings
            .get("bring_to_front_on_paste")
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
        "app-torchsnap-hello-world",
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
        GadgetIcon::Hero(name) => assert_eq!(name, "beaker"),
        other => panic!("expected a Heroicon, got {other:?}"),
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
            api = "0.19"
        "#;
    let m = Manifest::parse(toml).expect("should parse");
    match &m.gadget.icon {
        GadgetIcon::Asset(path) => assert_eq!(path, "assets/icon.webp"),
        other => panic!("expected an asset, got {other:?}"),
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
            api = "0.19"
        "#;
    let m = Manifest::parse(toml).expect("should parse");
    assert!(matches!(&m.gadget.icon, GadgetIcon::Asset(p) if p == "icon.webp"));
}

#[test]
fn an_emoji_icon_keeps_the_characters_after_the_prefix() {
    for (written, emoji) in [("emoji:🧮", "🧮"), ("emoji:", "")] {
        let toml = minimal("").replace("heroicons:beaker", written);
        let m = Manifest::parse(&toml).expect("should parse");
        assert!(
            matches!(&m.gadget.icon, GadgetIcon::Emoji(e) if e == emoji),
            "{written}: {:?}",
            m.gadget.icon
        );
    }
}

#[test]
fn a_data_url_icon_is_kept_whole() {
    let url = "data:image/svg+xml,<svg/>";
    let toml = minimal("").replace("heroicons:beaker", url);
    let m = Manifest::parse(&toml).expect("should parse");
    assert!(
        matches!(&m.gadget.icon, GadgetIcon::Data(d) if d == url),
        "{:?}",
        m.gadget.icon
    );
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
            api = "0.19"
        "#;
    let err = Manifest::parse(toml).unwrap_err();
    assert!(
        torchsnap_base::error::Chain(&err)
            .to_string()
            .contains("icon name"),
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
            api = "0.19"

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
            api = "0.19"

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
            api = "0.19"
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
            api = "0.19"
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
            api = "0.19"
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
            api = "0.19"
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
            api = "0.19"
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
            api = "0.19"
            author = "Unknown Author"
            license = "MIT"
        "#;
    // Unknown keys do not refuse the manifest; the host warns about
    // each in the gadget's console.
    let manifest = Manifest::parse(toml).expect("should parse despite unknown fields");
    assert_eq!(manifest.unknown_keys, ["gadget.author", "gadget.license"]);
}

/// Gadget views are out of scope (ADR 35), but a manifest written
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
            api = "0.19"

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
api = "0.19"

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
            "app-torchsnap-awake",
            include_str!("../../../../gadgets/app-torchsnap-awake/manifest.toml"),
        ),
        (
            "app-torchsnap-bangs",
            include_str!("../../../../gadgets/app-torchsnap-bangs/manifest.toml"),
        ),
        (
            "app-torchsnap-builtin-commands",
            include_str!("../../../../gadgets/app-torchsnap-builtin-commands/manifest.toml"),
        ),
        (
            "app-torchsnap-system-commands",
            include_str!("../../../../gadgets/app-torchsnap-system-commands/manifest.toml"),
        ),
        (
            "app-torchsnap-system-preferences",
            include_str!("../../../../gadgets/app-torchsnap-system-preferences/manifest.toml"),
        ),
        (
            "app-torchsnap-launcher",
            include_str!("../../../../gadgets/app-torchsnap-launcher/manifest.toml"),
        ),
        (
            "app-torchsnap-calculator",
            include_str!("../../../../gadgets/app-torchsnap-calculator/manifest.toml"),
        ),
        (
            "app-torchsnap-emoji-picker",
            include_str!("../../../../gadgets/app-torchsnap-emoji-picker/manifest.toml"),
        ),
        (
            "app-torchsnap-hello-world",
            include_str!("../../../../gadgets/app-torchsnap-hello-world/manifest.toml"),
        ),
        (
            "app-torchsnap-open-url",
            include_str!("../../../../gadgets/app-torchsnap-open-url/manifest.toml"),
        ),
        (
            "com-example-template",
            include_str!("../../../../gadgets/com-example-template/manifest.toml"),
        ),
        (
            "app-torchsnap-zerotier",
            include_str!("../../../../gadgets/app-torchsnap-zerotier/manifest.toml"),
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
        "../../../../gadgets/com-example-template/manifest.toml"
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
            ("view", None),
            ("stats", None),
        ]
    );
}

/// The gadgets in the repository are what authors copy, so none of
/// them shows the `frontend` tables or folder of the React views
/// (ADR 35).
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
        let granted = |f: fn(&PermissionsDef) -> bool| manifest.permissions.as_ref().is_some_and(f);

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

        let declared: [(&str, bool); 7] = [
            ("opener", granted(|p| p.opener.is_some())),
            ("http", granted(|p| p.http.is_some())),
            ("filesystem", granted(|p| p.filesystem.is_some())),
            ("command", granted(|p| !p.command.is_empty())),
            ("clipboard", granted(|p| p.clipboard)),
            (
                "sql_storage",
                manifest.storage.as_ref().is_some_and(|s| s.sql.is_some()),
            ),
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
