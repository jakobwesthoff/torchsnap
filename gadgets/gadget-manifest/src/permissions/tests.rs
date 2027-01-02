// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::permissions::SystemAction;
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
fn the_clipboard_watch_permission_is_a_flag_that_defaults_to_off() {
    for (tail, granted) in [
        ("[permissions]", false),
        ("[permissions]\nclipboard-watch = true", true),
        ("[permissions]\nclipboard-watch = false", false),
        // Writing the clipboard does not come with hearing of copies.
        ("[permissions]\nclipboard = true", false),
    ] {
        let manifest = Manifest::parse(&minimal(tail)).expect("should parse");
        let permissions = manifest.permissions.expect("permissions");
        assert_eq!(permissions.clipboard_watch, granted, "{tail:?}");
    }
}

#[test]
fn the_clipboard_watch_permission_takes_a_boolean_only() {
    let result = Manifest::parse(&minimal("[permissions]\nclipboard-watch = \"yes\""));

    let error = result.expect_err("a text is no flag");
    let why = std::error::Error::source(&error)
        .expect("what the parser saw")
        .to_string();
    assert!(why.contains("expected a boolean"), "{why}");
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
fn a_command_named_twice_is_granted_once() {
    let manifest = Manifest::parse(&minimal(
        "[permissions]\napp-commands = [\"quit\", \"quit\"]",
    ))
    .expect("should parse");
    let commands = manifest.permissions.expect("permissions").app_commands;
    assert_eq!(commands.len(), 1);
}

#[test]
fn a_command_the_host_does_not_have_refuses_the_manifest() {
    let error = Manifest::parse(&minimal(
        "[permissions]\napp-commands = [\"quit\", \"restart\"]",
    ))
    .expect_err("there is no `restart`");
    let chain = crate::chain::Chain(&error).to_string();
    assert!(chain.contains("unknown variant `restart`"), "{chain}");
}

#[test]
fn each_system_action_parses_under_the_name_it_reports() {
    for action in SystemAction::ALL {
        let manifest = Manifest::parse(&minimal(&format!(
            "[permissions]\nsystem-actions = [\"{}\"]",
            action.name()
        )))
        .expect("should parse");
        let actions = manifest.permissions.expect("permissions").system_actions;
        assert_eq!(actions.into_iter().collect::<Vec<_>>(), [action]);
    }
}

#[test]
fn a_system_action_the_host_does_not_have_refuses_the_manifest() {
    let error = Manifest::parse(&minimal(
        "[permissions]\nsystem-actions = [\"sleep\", \"hibernate\"]",
    ))
    .expect_err("there is no `hibernate`");
    let chain = crate::chain::Chain(&error).to_string();
    assert!(chain.contains("unknown variant `hibernate`"), "{chain}");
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
        (
            "[[permissions.command]]\nbinary = \"ls\"\n\
             argv = [{ kind = \"any-string\", pattern = \"[a-z]+\" }]",
            "pattern",
        ),
        (
            "[[permissions.command]]\nbinary = \"ls\"\n\
             argv = [{ kind = \"literal\", value = \"-l\", values = [\"-a\"] }]",
            "values",
        ),
        (
            "[[permissions.command]]\nbinary = \"ls\"\n\
             argv = [{ kind = \"rest\", constraint = { kind = \"any-string\", root = \"/tmp\" } }]",
            "root",
        ),
        (
            "[[permissions.command]]\nbinary = \"ls\"\n\
             env = { X = { kind = \"any-string\", value = \"x\" } }",
            "value",
        ),
    ]
    .into_iter()
    .filter_map(|(extra, key)| match Manifest::parse(&minimal(extra)) {
        Ok(_) => Some(format!("{extra}: parses")),
        Err(error) => {
            let text = crate::chain::Chain(&error).to_string();
            (!text.contains(&format!("unknown field `{key}`"))).then(|| format!("{extra}: {text}"))
        }
    })
    .collect::<Vec<_>>();
    assert!(accepted.is_empty(), "{accepted:#?}");
}
