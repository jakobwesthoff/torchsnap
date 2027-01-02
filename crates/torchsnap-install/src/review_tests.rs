// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use super::*;
use crate::decision::{InstallDecision, VersionRelation};
use crate::permission_groups::{Platform, group_permissions};
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_manifest::permissions::{AppCommand, LaunchableKind, SystemAction};
use torchsnap_gadget_manifest::test_support::gid;

fn manifest(version: &str, extra: &str) -> Manifest {
    Manifest::parse(&format!(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "{version}"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.20"
            {extra}
            "#
    ))
    .expect("test manifest parses")
}

/// A manifest with SQL storage whose database may grow to `max_size`,
/// the default when empty.
fn with_database(version: &str, max_size: &str) -> Manifest {
    let max_size = if max_size.is_empty() {
        String::new()
    } else {
        format!("max-size = \"{max_size}\"")
    };
    manifest(
        version,
        &format!("[storage.sql]\nmigrations = []\n{max_size}"),
    )
}

/// The change of the database grant when `incoming` replaces
/// `previous`, and what the review lists as removed.
fn database_change(previous: &Manifest, incoming: &Manifest) -> (Vec<Change>, usize) {
    let (items, removed) = permission_items(incoming, Some(previous));
    let changes = items
        .iter()
        .filter(|item| matches!(item.permission, Permission::SqlStorage { .. }))
        .map(|item| item.change)
        .collect();
    (changes, removed.len())
}

/// A larger database is a new grant the user reviews; a smaller or an
/// equal one asks for nothing new.
#[test]
fn an_update_that_raises_the_database_bound_counts_as_a_changed_permission() {
    let installed = with_database("1.0.0", "");

    assert_eq!(
        database_change(&installed, &with_database("1.1.0", "1 GiB")),
        (vec![Change::Added], 0)
    );
    assert_eq!(
        database_change(
            &with_database("1.0.0", "1 GiB"),
            &with_database("1.1.0", "512 MiB")
        ),
        (vec![Change::Unchanged], 0)
    );
    assert_eq!(
        database_change(&installed, &with_database("1.1.0", "256 MiB")),
        (vec![Change::Unchanged], 0)
    );
}

#[test]
fn an_update_that_drops_the_database_lists_it_as_removed() {
    let (items, removed) = permission_items(
        &manifest("1.1.0", ""),
        Some(&with_database("1.0.0", "1 GiB")),
    );

    assert!(items.is_empty());
    assert_eq!(
        kinds(&removed),
        [&Permission::SqlStorage {
            max_bytes: 1024 * 1024 * 1024
        }]
    );
}

#[test]
fn the_cards_name_the_database_bound_of_the_manifest() {
    let manifest = with_database("1.0.0", "1 GiB");

    let items = declared_permission_items(manifest.permissions.as_ref(), database_bytes(&manifest));

    assert_eq!(
        kinds(&items),
        [&Permission::SqlStorage {
            max_bytes: 1024 * 1024 * 1024
        }]
    );
}

fn kinds(items: &[PermissionItem]) -> Vec<&Permission> {
    items.iter().map(|item| &item.permission).collect()
}

const MINUTE_MS: u64 = 60 * 1000;
const MIB: u64 = 1024 * 1024;

/// The limits of a rule that sets no bound of its own.
fn no_bounds() -> CommandLimits {
    CommandLimits::of_rule(None, None, None)
}

const EVERYTHING: &str = r#"
        [storage.sql]
        migrations = ["migrations/001.sql"]

        [permissions]
        website-metadata = true
        clipboard = true
        clipboard-watch = true
        app-icons = true
        path-resolver = true
        inline-view = true
        app-commands = ["quit", "check-for-updates"]
        system-actions = ["restart", "lock-screen"]
        dark-mode = true
        launchables = ["settings-pane", "application"]

        [permissions.opener]
        schemes = ["https", "mailto"]
        open-path = true
        reveal-path = true

        [permissions.http]
        origins = ["https://api.example.com", "https://cdn.example.com"]

        [permissions.filesystem]
        read = ["${home}/.config/weather/*"]
        pick = true

        [[permissions.command]]
        binary = "/usr/bin/mdfind"
        argv = [{ kind = "literal", value = "-name" }, { kind = "any-string" }]
        timeout-ms-max = 1000
    "#;

// =========================================================
// Permission items
// =========================================================

#[test]
fn a_manifest_without_permissions_has_no_items() {
    let (items, removed) = permission_items(&manifest("1.0.0", ""), None);
    assert!(items.is_empty());
    assert!(removed.is_empty());
}

#[test]
fn a_local_network_origin_is_its_own_warning_item() {
    let (items, _) = permission_items(
        &manifest(
            "1.0.0",
            r#"
                [permissions.http]
                origins = ["http://nas.lan:8123"]
                local-network = ["http://nas.lan:8123"]
                "#,
        ),
        None,
    );

    let local = Permission::HttpLocalNetwork {
        origin: "http://nas.lan:8123".to_string(),
    };
    assert_eq!(
        kinds(&items),
        vec![
            &Permission::HttpOrigin {
                origin: "http://nas.lan:8123".to_string()
            },
            &local,
        ]
    );
    assert_eq!(severity(&local), Severity::Warning);
}

#[test]
fn every_permission_becomes_its_own_item() {
    let (items, _) = permission_items(&manifest("1.0.0", EVERYTHING), None);

    assert_eq!(
        kinds(&items),
        vec![
            &Permission::Command {
                binary: "/usr/bin/mdfind".to_string(),
                argv: vec![
                    ArgvRule::Literal {
                        value: "-name".to_string()
                    },
                    ArgvRule::AnyString,
                ],
                cwd: None,
                env: vec![],
                limits: CommandLimits {
                    timeout_ms: 1000,
                    output_bytes: 64 * MIB,
                    stdin_bytes: None,
                },
            },
            &Permission::HttpOrigin {
                origin: "https://api.example.com".to_string()
            },
            &Permission::HttpOrigin {
                origin: "https://cdn.example.com".to_string()
            },
            &Permission::OpenerOpenPath,
            &Permission::OpenerScheme {
                scheme: "https".to_string()
            },
            &Permission::OpenerScheme {
                scheme: "mailto".to_string()
            },
            &Permission::OpenerRevealPath,
            &Permission::FilesystemRead {
                pattern: "${home}/.config/weather/*".to_string()
            },
            &Permission::FilesystemPick,
            &Permission::Clipboard,
            &Permission::ClipboardWatch,
            &Permission::WebsiteMetadata,
            &Permission::SqlStorage {
                max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES
            },
            &Permission::AppIcons,
            &Permission::PathResolver,
            &Permission::InlineView,
            &Permission::AppCommand(AppCommand::Quit),
            &Permission::AppCommand(AppCommand::CheckForUpdates),
            &Permission::SystemAction(SystemAction::LockScreen),
            &Permission::SystemAction(SystemAction::Restart),
            &Permission::DarkMode,
            &Permission::Launchables(LaunchableKind::Application),
            &Permission::Launchables(LaunchableKind::SettingsPane),
        ]
    );
}

/// A gadget that only asks the user for a file declares no `read` pattern,
/// so `pick` is its one line in the review.
#[test]
fn asking_for_a_file_is_an_item_of_its_own() {
    let incoming = manifest("1.0.0", "[permissions.filesystem]\npick = true");

    let (items, _) = permission_items(&incoming, None);
    let groups = group_permissions(&items, &[], Platform::Linux);

    let lines: Vec<(&str, &str)> = groups
        .iter()
        .flat_map(|group| {
            group
                .entries
                .iter()
                .map(|entry| (group.title, entry.text.as_str()))
        })
        .collect();
    assert_eq!(lines, [("Files", "Can read files you choose")]);
    assert_eq!(items[0].severity, Severity::Notice);
}

#[test]
fn an_update_that_starts_to_ask_for_files_has_a_new_permission() {
    let installed = manifest("1.0.0", "[permissions.filesystem]\nread = [\"/tmp/*\"]");
    let incoming = manifest(
        "1.1.0",
        "[permissions.filesystem]\nread = [\"/tmp/*\"]\npick = true",
    );

    let (items, removed) = permission_items(&incoming, Some(&installed));

    let changes: Vec<Change> = items.iter().map(|item| item.change).collect();
    assert_eq!(changes, [Change::Unchanged, Change::Added]);
    assert!(removed.is_empty());
}

#[test]
fn argv_constraints_map_one_to_one() {
    let (items, _) = permission_items(
        &manifest(
            "1.0.0",
            r#"
                [[permissions.command]]
                binary = "git"
                argv = [
                    { kind = "enum", values = ["status", "log"] },
                    { kind = "glob", pattern = "*.md" },
                    { kind = "regex", pattern = "^[a-f0-9]+$" },
                    { kind = "path-under", root = "${home}" },
                    { kind = "rest", constraint = { kind = "any-string" } },
                ]
                "#,
        ),
        None,
    );

    assert_eq!(
        kinds(&items),
        vec![&Permission::Command {
            binary: "git".to_string(),
            argv: vec![
                ArgvRule::Enum {
                    values: vec!["status".to_string(), "log".to_string()]
                },
                ArgvRule::Glob {
                    pattern: "*.md".to_string()
                },
                ArgvRule::Regex {
                    pattern: "^[a-f0-9]+$".to_string()
                },
                ArgvRule::PathUnder {
                    root: "${home}".to_string()
                },
                ArgvRule::Rest {
                    constraint: Box::new(ArgvRule::AnyString)
                },
            ],
            cwd: None,
            env: vec![],
            limits: no_bounds(),
        }]
    );
}

#[test]
fn command_items_carry_the_rule_cwd() {
    let (items, _) = permission_items(
        &manifest(
            "1.0.0",
            "[[permissions.command]]\nbinary = \"git\"\ncwd = \"${home}/projects\"\n",
        ),
        None,
    );

    assert_eq!(
        kinds(&items),
        vec![&Permission::Command {
            binary: "git".to_string(),
            argv: vec![],
            cwd: Some("${home}/projects".to_string()),
            env: vec![],
            limits: no_bounds(),
        }]
    );
}

#[test]
fn command_items_carry_the_declared_env() {
    let (items, _) = permission_items(
        &manifest(
            "1.0.0",
            r#"
                [[permissions.command]]
                binary = "git"
                [permissions.command.env]
                LC_ALL = { kind = "enum", values = ["C"] }
                GIT_AUTHOR_NAME = { kind = "any-string" }
                "#,
        ),
        None,
    );

    assert_eq!(
        kinds(&items),
        vec![&Permission::Command {
            binary: "git".to_string(),
            argv: vec![],
            cwd: None,
            env: vec![
                EnvRule {
                    key: "GIT_AUTHOR_NAME".to_string(),
                    value: ArgvRule::AnyString,
                },
                EnvRule {
                    key: "LC_ALL".to_string(),
                    value: ArgvRule::Enum {
                        values: vec!["C".to_string()]
                    },
                },
            ],
            limits: no_bounds(),
        }]
    );
}

/// The working directory bounds what a call may do, so a version
/// that widens it asks for a new grant.
#[test]
fn a_changed_cwd_on_the_same_rule_is_one_removal_and_one_addition() {
    let previous = manifest(
        "1.0.0",
        "[[permissions.command]]\nbinary = \"git\"\ncwd = \"${home}/projects\"\n",
    );
    let incoming = manifest(
        "2.0.0",
        "[[permissions.command]]\nbinary = \"git\"\ncwd = \"${home}\"\n",
    );

    let (items, removed) = permission_items(&incoming, Some(&previous));

    assert_eq!(items[0].change, Change::Added);
    assert_eq!(removed.len(), 1);
}

// =========================================================
// Severity
// =========================================================

#[test]
fn an_origin_naming_a_private_destination_is_a_warning() {
    for origin in [
        "http://localhost:9993",
        "http://127.0.0.1:9993",
        "http://[::1]:9993",
        "http://192.168.1.10:8080",
        "http://[fd00::10]",
    ] {
        let permission = Permission::HttpOrigin {
            origin: origin.to_string(),
        };
        assert_eq!(severity(&permission), Severity::Warning, "{origin}");
    }
}

#[test]
fn private_place_tells_this_machine_from_the_local_network_and_the_rest() {
    for (origin, place) in [
        ("http://localhost:9993", Some(PrivatePlace::ThisMachine)),
        ("http://127.0.0.1:9993", Some(PrivatePlace::ThisMachine)),
        ("http://[::1]:9993", Some(PrivatePlace::ThisMachine)),
        ("http://192.168.1.10:8080", Some(PrivatePlace::LocalNetwork)),
        ("http://[fd00::10]", Some(PrivatePlace::LocalNetwork)),
        ("https://8.8.8.8", None),
        ("https://[2606:4700:4700::1111]", None),
        ("https://api.example.com", None),
        ("not an origin", None),
    ] {
        assert_eq!(private_place(origin), place, "{origin}");
    }
}

#[test]
fn severity_follows_the_documented_rules() {
    let cases = [
        (
            Permission::Command {
                binary: "ls".to_string(),
                argv: vec![],
                cwd: None,
                env: vec![],
                limits: no_bounds(),
            },
            Severity::Warning,
        ),
        (
            Permission::HttpOrigin {
                origin: "*".to_string(),
            },
            Severity::Warning,
        ),
        (
            Permission::HttpOrigin {
                origin: "https://api.example.com".to_string(),
            },
            Severity::Notice,
        ),
        (Permission::OpenerOpenPath, Severity::Warning),
        (
            Permission::OpenerScheme {
                scheme: "https".to_string(),
            },
            Severity::Notice,
        ),
        (Permission::OpenerRevealPath, Severity::Notice),
        (
            Permission::FilesystemRead {
                pattern: "/tmp/*".to_string(),
            },
            Severity::Notice,
        ),
        (Permission::FilesystemPick, Severity::Notice),
        (Permission::Clipboard, Severity::Notice),
        (Permission::ClipboardWatch, Severity::Warning),
        (Permission::WebsiteMetadata, Severity::Notice),
        (
            Permission::SqlStorage {
                max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
            },
            Severity::Info,
        ),
        (Permission::AppIcons, Severity::Info),
        (Permission::PathResolver, Severity::Info),
        (Permission::InlineView, Severity::Notice),
        (Permission::AppCommand(AppCommand::Quit), Severity::Notice),
        (
            Permission::SystemAction(SystemAction::Restart),
            Severity::Notice,
        ),
    ];
    for (permission, expected) in cases {
        assert_eq!(severity(&permission), expected, "{permission:?}");
    }
}

// =========================================================
// The database is granted by `[storage.sql]` alone
// =========================================================

#[test]
fn the_review_shows_no_settings_or_frecency_line() {
    let (items, _) = permission_items(&manifest("1.0.0", EVERYTHING), None);
    let lines: Vec<String> = items
        .iter()
        .map(|item| format!("{:?}", item.permission))
        .collect();
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("Settings") || line.starts_with("Frecency")),
        "{lines:?}"
    );
}

#[test]
fn the_review_shows_sql_storage_for_a_storage_table_alone() {
    let incoming = manifest("1.0.0", "[storage.sql]\nmigrations = []");

    let (items, _) = permission_items(&incoming, None);

    assert_eq!(
        kinds(&items),
        vec![&Permission::SqlStorage {
            max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES
        }]
    );
}

#[test]
fn the_cards_show_the_database_of_a_gadget_without_permissions() {
    let items = declared_permission_items(None, Some(512 * MIB));

    assert_eq!(
        kinds(&items),
        vec![&Permission::SqlStorage {
            max_bytes: 512 * MIB
        }]
    );
    assert!(declared_permission_items(None, None).is_empty());
}

// =========================================================
// Changes against the replaced version
// =========================================================

#[test]
fn a_fresh_install_marks_every_item_added() {
    let (items, removed) = permission_items(&manifest("1.0.0", EVERYTHING), None);

    assert!(items.iter().all(|item| item.change == Change::Added));
    assert!(removed.is_empty());
}

#[test]
fn a_version_that_adds_the_clipboard_watch_shows_it_as_added() {
    let previous = manifest("1.0.0", "[permissions]\nclipboard = true");
    let incoming = manifest(
        "2.0.0",
        "[permissions]\nclipboard = true\nclipboard-watch = true",
    );

    let (items, removed) = permission_items(&incoming, Some(&previous));

    let changes: Vec<_> = items
        .iter()
        .map(|item| (&item.permission, item.change))
        .collect();
    assert_eq!(
        changes,
        vec![
            (&Permission::Clipboard, Change::Unchanged),
            (&Permission::ClipboardWatch, Change::Added),
        ]
    );
    assert!(removed.is_empty());
}

#[test]
fn a_version_that_adds_the_inline_view_permission_shows_it_as_added() {
    let previous = manifest("1.0.0", "[permissions]\nclipboard = true");
    let incoming = manifest(
        "2.0.0",
        "[permissions]\nclipboard = true\ninline-view = true",
    );

    let (items, removed) = permission_items(&incoming, Some(&previous));

    let changes: Vec<_> = items
        .iter()
        .map(|item| (&item.permission, item.change))
        .collect();
    assert_eq!(
        changes,
        vec![
            (&Permission::Clipboard, Change::Unchanged),
            (&Permission::InlineView, Change::Added),
        ]
    );
    assert!(removed.is_empty());
}

#[test]
fn a_replace_marks_unchanged_added_and_removed_items() {
    let previous = manifest(
        "1.0.0",
        r#"
            [permissions]
            clipboard = true
            [permissions.http]
            origins = ["https://old.example.com", "https://api.example.com"]
            "#,
    );
    let incoming = manifest(
        "2.0.0",
        r#"
            [permissions]
            clipboard = true
            [permissions.http]
            origins = ["https://api.example.com", "*"]
            "#,
    );

    let (items, removed) = permission_items(&incoming, Some(&previous));

    let changes: Vec<_> = items
        .iter()
        .map(|item| (&item.permission, item.change))
        .collect();
    assert_eq!(
        changes,
        vec![
            (
                &Permission::HttpOrigin {
                    origin: "https://api.example.com".to_string()
                },
                Change::Unchanged
            ),
            (
                &Permission::HttpOrigin {
                    origin: "*".to_string()
                },
                Change::Added
            ),
            (&Permission::Clipboard, Change::Unchanged),
        ]
    );
    assert_eq!(
        kinds(&removed),
        vec![&Permission::HttpOrigin {
            origin: "https://old.example.com".to_string()
        }]
    );
    assert!(removed.iter().all(|item| item.change == Change::Removed));
}

/// A rule for the same binary with a different argv is a different
/// grant: the old one goes, the new one comes.
#[test]
fn a_changed_argv_on_the_same_binary_is_one_removal_and_one_addition() {
    let previous = manifest(
        "1.0.0",
        "[[permissions.command]]\nbinary = \"git\"\nargv = [{ kind = \"literal\", value = \"status\" }]\n",
    );
    let incoming = manifest(
        "2.0.0",
        "[[permissions.command]]\nbinary = \"git\"\nargv = [{ kind = \"any-string\" }]\n",
    );

    let (items, removed) = permission_items(&incoming, Some(&previous));

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].change, Change::Added);
    assert_eq!(removed.len(), 1);
}

/// A manifest with one `git` rule carrying `bounds`, the lines of its
/// limit keys.
fn with_command_bounds(version: &str, bounds: &str) -> Manifest {
    manifest(
        version,
        &format!("[[permissions.command]]\nbinary = \"git\"\n{bounds}\n"),
    )
}

/// The limits of the one command rule of `manifest`.
fn command_limits_of(manifest: &Manifest) -> CommandLimits {
    let (items, _) = permission_items(manifest, None);
    let Permission::Command { limits, .. } = &items[0].permission else {
        panic!("the first item is the command rule");
    };
    limits.clone()
}

#[test]
fn command_items_carry_the_enforced_limits() {
    let (items, _) = permission_items(&manifest("1.0.0", EVERYTHING), None);
    let Permission::Command { limits, .. } = &items[0].permission else {
        panic!("the first item is the command rule");
    };

    assert_eq!(
        *limits,
        CommandLimits {
            timeout_ms: 1000,
            output_bytes: 64 * MIB,
            stdin_bytes: None,
        }
    );
}

#[test]
fn a_rule_without_bounds_carries_the_host_ceilings() {
    let limits = command_limits_of(&with_command_bounds("1.0.0", ""));

    assert_eq!(
        limits,
        CommandLimits {
            timeout_ms: 30 * MINUTE_MS,
            output_bytes: 64 * MIB,
            stdin_bytes: None,
        }
    );
}

#[test]
fn each_bound_of_a_rule_is_carried_on_its_own() {
    let timeout = command_limits_of(&with_command_bounds("1.0.0", "timeout-ms-max = 5000"));
    assert_eq!(timeout.timeout_ms, 5000);
    assert_eq!(timeout.output_bytes, 64 * MIB);
    assert_eq!(timeout.stdin_bytes, None);

    let output = command_limits_of(&with_command_bounds("1.0.0", "max-output-bytes = 1024"));
    assert_eq!(output.timeout_ms, 30 * MINUTE_MS);
    assert_eq!(output.output_bytes, 1024);
    assert_eq!(output.stdin_bytes, None);

    let stdin = command_limits_of(&with_command_bounds("1.0.0", "max-stdin-bytes = 4096"));
    assert_eq!(stdin.timeout_ms, 30 * MINUTE_MS);
    assert_eq!(stdin.output_bytes, 64 * MIB);
    assert_eq!(stdin.stdin_bytes, Some(4096));
}

#[test]
fn a_bound_above_the_host_maximum_is_carried_as_the_maximum() {
    let limits = command_limits_of(&with_command_bounds(
        "1.0.0",
        "timeout-ms-max = 7200000\nmax-output-bytes = 1073741824",
    ));

    assert_eq!(limits.timeout_ms, 30 * MINUTE_MS);
    assert_eq!(limits.output_bytes, 64 * MIB);
}

#[test]
fn a_rule_that_names_only_the_stdin_bound_gets_the_host_maximum_for_the_others() {
    let (items, _) = permission_items(
        &with_command_bounds("1.0.0", "timeout-ms-max = 1000\nmax-stdin-bytes = 8"),
        None,
    );

    let Permission::Command { limits, .. } = &items[0].permission else {
        panic!("the first item is the command rule");
    };

    assert_eq!(
        limits,
        &CommandLimits {
            timeout_ms: 1000,
            output_bytes: 64 * MIB,
            stdin_bytes: Some(8),
        }
    );
}

// =========================================================
// Command limits in a replace
// =========================================================

/// The change of the `git` rule when a version with `incoming` bounds
/// replaces one with `previous` bounds, and the number of removed
/// items.
fn limits_change(previous: &str, incoming: &str) -> (Change, usize) {
    let (items, removed) = permission_items(
        &with_command_bounds("2.0.0", incoming),
        Some(&with_command_bounds("1.0.0", previous)),
    );
    (items[0].change, removed.len())
}

#[test]
fn a_raised_command_bound_asks_for_a_new_grant_without_removing_the_old_one() {
    for (previous, incoming) in [
        ("timeout-ms-max = 1000", "timeout-ms-max = 2000"),
        ("max-output-bytes = 1024", "max-output-bytes = 2048"),
        ("max-stdin-bytes = 1024", "max-stdin-bytes = 2048"),
        ("timeout-ms-max = 1000", ""),
        ("max-stdin-bytes = 1024", ""),
        ("", ""),
    ] {
        let expected = if previous == incoming {
            (Change::Unchanged, 0)
        } else {
            (Change::Added, 0)
        };
        assert_eq!(
            limits_change(previous, incoming),
            expected,
            "{previous:?} -> {incoming:?}"
        );
    }
}

#[test]
fn a_lowered_command_bound_asks_for_nothing_new() {
    for (previous, incoming) in [
        ("timeout-ms-max = 2000", "timeout-ms-max = 1000"),
        ("max-output-bytes = 2048", "max-output-bytes = 1024"),
        ("max-stdin-bytes = 2048", "max-stdin-bytes = 1024"),
        ("", "max-stdin-bytes = 1024"),
        ("", "timeout-ms-max = 1000"),
    ] {
        assert_eq!(
            limits_change(previous, incoming),
            (Change::Unchanged, 0),
            "{previous:?} -> {incoming:?}"
        );
    }
}

#[test]
fn a_bound_raised_and_another_lowered_asks_for_a_new_grant() {
    assert_eq!(
        limits_change(
            "timeout-ms-max = 1000\nmax-output-bytes = 2048",
            "timeout-ms-max = 2000\nmax-output-bytes = 1024",
        ),
        (Change::Added, 0)
    );
}

#[test]
fn a_bound_raised_beyond_the_host_maximum_changes_nothing_the_host_enforces() {
    assert_eq!(
        limits_change("timeout-ms-max = 7200000", "timeout-ms-max = 10800000"),
        (Change::Unchanged, 0)
    );
    assert_eq!(
        limits_change("", "max-output-bytes = 1073741824"),
        (Change::Unchanged, 0)
    );
}

#[test]
fn a_stdin_bound_of_any_size_is_below_no_bound_at_all() {
    assert_eq!(
        limits_change("max-stdin-bytes = 9223372036854775807", ""),
        (Change::Added, 0)
    );
}

#[test]
fn a_changed_command_limit_leaves_the_other_rules_unchanged() {
    let rules = |bound: &str| {
        manifest(
            if bound == "old" { "1.0.0" } else { "2.0.0" },
            &format!(
                "[[permissions.command]]\nbinary = \"git\"\n{}\n\
                     [[permissions.command]]\nbinary = \"ls\"\n",
                if bound == "old" {
                    "timeout-ms-max = 1000"
                } else {
                    "timeout-ms-max = 2000"
                }
            ),
        )
    };

    let (items, removed) = permission_items(&rules("new"), Some(&rules("old")));

    assert_eq!(
        items.iter().map(|item| item.change).collect::<Vec<_>>(),
        [Change::Added, Change::Unchanged]
    );
    assert!(removed.is_empty());
}

#[test]
fn a_changed_argv_or_folder_still_lists_the_old_rule_as_removed() {
    let previous = manifest(
        "1.0.0",
        "[[permissions.command]]\nbinary = \"git\"\ntimeout-ms-max = 1000\n",
    );
    let incoming = manifest(
        "2.0.0",
        "[[permissions.command]]\nbinary = \"git\"\ncwd = \"${home}\"\ntimeout-ms-max = 1000\n",
    );

    let (items, removed) = permission_items(&incoming, Some(&previous));

    assert_eq!(items[0].change, Change::Added);
    assert_eq!(removed.len(), 1);
}

// =========================================================
// The review
// =========================================================

#[test]
fn a_replace_review_carries_both_versions_and_their_relation() {
    let previous = manifest("1.0.0", "");
    let incoming = manifest("0.9.0", "");
    let decision = InstallDecision::Replace {
        previous: Box::new(previous),
        relation: VersionRelation::Downgrade,
    };

    let review = build_review(
        &incoming,
        Path::new("/downloads/weather.torchsnap"),
        None,
        &decision,
    );

    assert_eq!(
        review.action,
        ReviewAction::Replace {
            previous_version: "1.0.0".to_string(),
            relation: VersionRelation::Downgrade,
        }
    );
}

#[test]
fn a_rejected_review_carries_the_reason() {
    let decision = InstallDecision::Reject {
        reason: "Bundled gadgets cannot be replaced.".to_string(),
        detail: None,
    };

    let review = build_review(
        &manifest("1.0.0", ""),
        Path::new("/x.torchsnap"),
        None,
        &decision,
    );

    assert_eq!(
        review.action,
        ReviewAction::Reject {
            reason: "Bundled gadgets cannot be replaced.".to_string(),
            detail: None,
        }
    );
}

/// A replace review lists what the new version asks for and what it drops.
#[test]
fn a_replace_review_lists_the_asked_and_the_removed_permissions() {
    let previous = manifest("1.0.0", "[permissions]\nclipboard = true\n");
    let incoming = manifest(
        "1.1.0",
        r#"
            [permissions]
            app-icons = true
            [permissions.http]
            origins = ["*"]
            [[permissions.command]]
            binary = "git"
            argv = [{ kind = "literal", value = "log" }]
            cwd = "${home}/projects"
            [permissions.command.env]
            GIT_AUTHOR_NAME = { kind = "any-string" }
            [[permissions.command]]
            binary = "osascript"
            "#,
    );
    let decision = InstallDecision::Replace {
        previous: Box::new(previous),
        relation: VersionRelation::Upgrade,
    };

    let review = build_review(
        &incoming,
        Path::new("/downloads/weather.torchsnap"),
        None,
        &decision,
    );

    assert_eq!(
        review.gadget,
        GadgetSummary {
            id: gid("weather"),
            name: "Weather".into(),
            description: "Forecasts".into(),
            version: "1.1.0".into(),
        }
    );
    assert_eq!(review.source_path, "/downloads/weather.torchsnap");
    assert_eq!(review.provenance, None);
    assert_eq!(
        review.action,
        ReviewAction::Replace {
            previous_version: "1.0.0".into(),
            relation: VersionRelation::Upgrade,
        }
    );
    let item = |permission, severity, change| PermissionItem {
        permission,
        severity,
        change,
    };
    assert_eq!(
        review.permissions,
        vec![
            item(
                Permission::Command {
                    binary: "git".into(),
                    argv: vec![ArgvRule::Literal {
                        value: "log".into()
                    }],
                    cwd: Some("${home}/projects".into()),
                    env: vec![EnvRule {
                        key: "GIT_AUTHOR_NAME".into(),
                        value: ArgvRule::AnyString,
                    }],
                    limits: CommandLimits {
                        timeout_ms: 1_800_000,
                        output_bytes: 64 * 1024 * 1024,
                        stdin_bytes: None,
                    },
                },
                Severity::Warning,
                Change::Added,
            ),
            item(
                Permission::Command {
                    binary: "osascript".into(),
                    argv: vec![],
                    cwd: None,
                    env: vec![],
                    limits: CommandLimits {
                        timeout_ms: 1_800_000,
                        output_bytes: 64 * 1024 * 1024,
                        stdin_bytes: None,
                    },
                },
                Severity::Warning,
                Change::Added,
            ),
            item(
                Permission::HttpOrigin { origin: "*".into() },
                Severity::Warning,
                Change::Added,
            ),
            item(Permission::AppIcons, Severity::Info, Change::Added),
        ]
    );
    assert_eq!(
        review.removed_permissions,
        vec![item(
            Permission::Clipboard,
            Severity::Notice,
            Change::Removed
        )]
    );
}

// =========================================================
// Declared permissions
// =========================================================

#[test]
fn a_manifests_declared_grants_list_as_unchanged_items() {
    let loaded = manifest("1.0.0", "[permissions]\nclipboard = true\n");

    let items = declared_permission_items(loaded.permissions.as_ref(), None);

    assert_eq!(kinds(&items), vec![&Permission::Clipboard]);
    assert_eq!(items[0].change, Change::Unchanged);
    assert!(declared_permission_items(None, None).is_empty());
}

#[test]
fn a_review_carries_the_download_provenance() {
    let provenance = Provenance {
        download_url: Some(
            "https://github.com/acme/weather/releases/download/v1/weather.torchsnap".to_string(),
        ),
        referrer_url: None,
        downloaded_by: Some("Safari".to_string()),
    };

    let review = build_review(
        &manifest("1.0.0", ""),
        Path::new("/downloads/weather.torchsnap"),
        Some(provenance.clone()),
        &InstallDecision::Fresh,
    );

    assert_eq!(review.provenance, Some(provenance));
    assert_eq!(review.action, ReviewAction::Install);
}
