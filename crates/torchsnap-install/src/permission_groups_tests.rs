// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::decision::InstallDecision;
use crate::review::{EnvRule, build_review};
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_manifest::permissions::{LaunchableKind, SystemAction};

fn item(permission: Permission, severity: Severity, change: Change) -> PermissionItem {
    PermissionItem {
        permission,
        severity,
        change,
    }
}

fn notice(permission: Permission) -> PermissionItem {
    item(permission, Severity::Notice, Change::Unchanged)
}

fn info(permission: Permission) -> PermissionItem {
    item(permission, Severity::Info, Change::Unchanged)
}

fn warning(permission: Permission) -> PermissionItem {
    item(permission, Severity::Warning, Change::Unchanged)
}

fn command(binary: &str, argv: Vec<ArgvRule>, cwd: Option<&str>, env: Vec<EnvRule>) -> Permission {
    Permission::Command {
        binary: binary.to_string(),
        argv,
        cwd: cwd.map(str::to_string),
        env,
        limits: CommandLimits::of_rule(None, None, None),
    }
}

fn literal(value: &str) -> ArgvRule {
    ArgvRule::Literal {
        value: value.to_string(),
    }
}

fn read(pattern: &str) -> Permission {
    Permission::FilesystemRead {
        pattern: pattern.to_string(),
    }
}

fn zerotier_like() -> Vec<PermissionItem> {
    vec![
        notice(Permission::HttpOrigin {
            origin: "http://localhost:9993".to_string(),
        }),
        notice(read("${xdg-config}/ZeroTier/One/authtoken.secret")),
        notice(read(
            "/Library/Application Support/ZeroTier/One/authtoken.secret",
        )),
        notice(read("/var/lib/zerotier-one/authtoken.secret")),
        notice(read("C:\\ProgramData\\ZeroTier\\One\\authtoken.secret")),
        notice(Permission::Clipboard),
        info(Permission::PathResolver),
        info(Permission::SqlStorage {
            max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
        }),
    ]
}

#[test]
fn the_database_grant_names_a_bound_other_than_the_default() {
    for (max_bytes, text) in [
        (
            torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
            "its own database",
        ),
        (512 * 1024 * 1024, "its own database of up to 512 MiB"),
        (4 * 1024 * 1024 * 1024, "its own database of up to 4 GiB"),
        (1536 * 1024, "its own database of up to 1536 KiB"),
    ] {
        let groups = group_permissions(
            &[info(Permission::SqlStorage { max_bytes })],
            &[],
            Platform::MacOs,
        );
        let entries: Vec<&GroupEntry> = groups
            .iter()
            .flat_map(|group| group.entries.iter())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, text);
    }
}

fn texts(entries: &[GroupEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.text.as_str()).collect()
}

#[test]
fn groups_permissions_by_what_they_touch_in_a_fixed_order() {
    let groups = group_permissions(
        &[
            info(Permission::PathResolver),
            notice(Permission::OpenerScheme {
                scheme: "https".to_string(),
            }),
            notice(Permission::Clipboard),
            warning(command("/usr/bin/mdfind", vec![], None, vec![])),
            notice(read("/tmp/*")),
            notice(Permission::HttpOrigin {
                origin: "https://api.example.com".to_string(),
            }),
        ],
        &[],
        Platform::MacOs,
    );

    let titles: Vec<&str> = groups.iter().map(|group| group.title).collect();
    assert_eq!(
        titles,
        vec![
            "Runs programs",
            "Network",
            "Files",
            "Opens links",
            "Clipboard",
            "Own data"
        ]
    );
}

#[test]
fn leaves_out_groups_without_entries() {
    let groups = group_permissions(&[notice(Permission::Clipboard)], &[], Platform::MacOs);

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, GroupId::Clipboard);
    assert!(group_permissions(&[], &[], Platform::MacOs).is_empty());
}

#[test]
fn an_origin_naming_a_private_destination_says_where_it_points() {
    let cases = [
        ("http://localhost:9993", "http://localhost:9993 on this Mac"),
        ("http://127.0.0.1:9993", "http://127.0.0.1:9993 on this Mac"),
        ("http://[::1]:9993", "http://[::1]:9993 on this Mac"),
        (
            "http://192.168.1.10:8080",
            "http://192.168.1.10:8080 on your local network",
        ),
        (
            "http://[fd00::10]",
            "http://[fd00::10] on your local network",
        ),
        ("https://api.example.com", "https://api.example.com"),
    ];
    for (origin, text) in cases {
        let groups = group_permissions(
            &[warning(Permission::HttpOrigin {
                origin: origin.to_string(),
            })],
            &[],
            Platform::MacOs,
        );
        assert_eq!(groups[0].entries[0].text, text, "{origin}");
    }
}

#[test]
fn an_origin_on_the_computer_itself_calls_it_a_mac_only_on_macos() {
    for (platform, text) in [
        (Platform::MacOs, "http://localhost:9993 on this Mac"),
        (Platform::Linux, "http://localhost:9993 on this computer"),
        (Platform::Windows, "http://localhost:9993 on this computer"),
    ] {
        let groups = group_permissions(
            &[warning(Permission::HttpOrigin {
                origin: "http://localhost:9993".to_string(),
            })],
            &[],
            platform,
        );
        assert_eq!(groups[0].entries[0].text, text, "{platform:?}");
    }
}

#[test]
fn a_local_network_origin_reads_as_on_the_local_network() {
    let groups = group_permissions(
        &[warning(Permission::HttpLocalNetwork {
            origin: "http://nas.lan:8123".to_string(),
        })],
        &[],
        Platform::MacOs,
    );

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, GroupId::Network);
    assert_eq!(
        groups[0].entries[0].text,
        "http://nas.lan:8123 on your local network"
    );
}

#[test]
fn describes_each_entry_in_plain_words() {
    let groups = group_permissions(
        &[
            warning(command(
                "/usr/bin/mdfind",
                vec![literal("-name"), ArgvRule::AnyString],
                None,
                vec![],
            )),
            warning(Permission::HttpOrigin {
                origin: "*".to_string(),
            }),
            warning(Permission::OpenerOpenPath),
            notice(Permission::OpenerRevealPath),
            notice(read("${home}/.config/weather/*")),
            notice(Permission::OpenerScheme {
                scheme: "mailto".to_string(),
            }),
            notice(Permission::Clipboard),
            info(Permission::AppIcons),
        ],
        &[],
        Platform::MacOs,
    );

    let by_group = |id: GroupId| -> Vec<(String, Option<String>)> {
        groups
            .iter()
            .find(|group| group.id == id)
            .expect("group is present")
            .entries
            .iter()
            .map(|entry| (entry.text.clone(), entry.detail.clone()))
            .collect()
    };
    assert_eq!(
        by_group(GroupId::Programs),
        vec![(
            "/usr/bin/mdfind".to_string(),
            Some("with \"-name\", any text".to_string())
        )]
    );
    assert_eq!(
        by_group(GroupId::Network),
        vec![("any website".to_string(), None)]
    );
    assert_eq!(
        by_group(GroupId::Files),
        vec![
            ("open any file and start any app".to_string(), None),
            ("show files in the file manager".to_string(), None),
            ("read ~/.config/weather/*".to_string(), None),
        ]
    );
    assert_eq!(
        by_group(GroupId::Links),
        vec![("mailto: links".to_string(), None)]
    );
    assert_eq!(
        by_group(GroupId::Clipboard),
        vec![(
            "put text, files or images on the clipboard".to_string(),
            None
        )]
    );
    assert_eq!(
        by_group(GroupId::OwnData),
        vec![("the app icon cache".to_string(), None)]
    );
}

#[test]
fn each_app_command_is_an_entry_of_its_own() {
    let commands = [
        AppCommand::Quit,
        AppCommand::OpenSettings,
        AppCommand::CheckForUpdates,
        AppCommand::OpenDeveloperTools,
    ]
    .map(|command| notice(Permission::AppCommand(command)));

    let groups = group_permissions(&commands, &[], Platform::MacOs);

    let [group] = groups.as_slice() else {
        panic!("one group: {groups:?}");
    };
    assert_eq!(group.title, "Controls Torchsnap");
    assert!(!group.broad);
    let entries: Vec<&str> = group
        .entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert_eq!(
        entries,
        vec![
            "quit Torchsnap",
            "open the settings",
            "check for a new version",
            "open the developer tools",
        ]
    );
}

#[test]
fn the_clipboard_watch_has_a_warning_line_beside_the_write() {
    let groups = group_permissions(
        &[
            notice(Permission::Clipboard),
            warning(Permission::ClipboardWatch),
        ],
        &[],
        Platform::Linux,
    );

    let [group] = groups.as_slice() else {
        panic!("one group: {groups:?}");
    };
    assert_eq!(group.title, "Clipboard");
    assert!(group.broad);
    let lines: Vec<(&str, Option<&str>, bool)> = group
        .entries
        .iter()
        .map(|entry| (entry.text.as_str(), entry.detail.as_deref(), entry.broad))
        .collect();
    assert_eq!(
        lines,
        vec![
            ("put text, files or images on the clipboard", None, false),
            (
                "read everything you copy, in any app",
                Some("Also while the launcher is closed."),
                true,
            ),
        ]
    );
}

#[test]
fn each_system_action_dark_mode_and_each_kind_of_launchable_have_a_line() {
    let mut actions = SystemAction::ALL
        .map(|action| notice(Permission::SystemAction(action)))
        .to_vec();
    actions.push(notice(Permission::DarkMode));
    actions.extend(LaunchableKind::ALL.map(|kind| notice(Permission::Launchables(kind))));

    let groups = group_permissions(&actions, &[], Platform::MacOs);

    let [group] = groups.as_slice() else {
        panic!("one group: {groups:?}");
    };
    assert_eq!(group.title, "Controls your computer");
    assert!(!group.broad);
    let entries: Vec<&str> = group
        .entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert_eq!(
        entries,
        vec![
            "lock the screen",
            "put the computer to sleep",
            "restart the computer",
            "shut the computer down",
            "log you out",
            "empty the trash",
            "start the screen saver",
            "eject a disc",
            "read and change dark mode",
            "see which applications are installed and open them",
            "see the pages of the system settings and open them",
        ]
    );
}

#[test]
fn describes_the_inline_view_in_its_own_group_after_the_others() {
    let groups = group_permissions(
        &[
            info(Permission::PathResolver),
            notice(Permission::InlineView),
            notice(Permission::Clipboard),
        ],
        &[],
        Platform::MacOs,
    );

    let ids: Vec<GroupId> = groups.iter().map(|group| group.id).collect();
    assert_eq!(
        ids,
        vec![GroupId::Clipboard, GroupId::OwnData, GroupId::Interface]
    );
    let interface = groups.last().expect("the interface group");
    assert_eq!(interface.title, "Shows content in the launcher");
    assert_eq!(interface.icon, "heroicons:rectangle-stack");
    assert_eq!(interface.note, None);
    assert!(!interface.broad);
    let entries: Vec<&str> = interface
        .entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert_eq!(
        entries,
        vec!["an answer above the results, without you asking for the gadget"]
    );
}

#[test]
fn describes_the_remaining_grants() {
    let groups = group_permissions(
        &[
            notice(Permission::WebsiteMetadata),
            info(Permission::AppIcons),
            info(Permission::PathResolver),
            info(Permission::SqlStorage {
                max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
            }),
            notice(Permission::HttpOrigin {
                origin: "https://api.example.com".to_string(),
            }),
        ],
        &[],
        Platform::MacOs,
    );

    assert_eq!(
        texts(&groups[0].entries),
        vec!["website titles and icons", "https://api.example.com"]
    );
    assert_eq!(
        texts(&groups[1].entries),
        vec![
            "the app icon cache",
            "standard folder locations",
            "its own database",
        ]
    );
}

#[test]
fn a_command_without_arguments_says_so() {
    let groups = group_permissions(
        &[warning(command("git", vec![], None, vec![]))],
        &[],
        Platform::MacOs,
    );

    assert_eq!(
        groups[0].entries[0].detail.as_deref(),
        Some("without arguments")
    );
}

#[test]
fn names_the_folder_a_command_rule_may_run_in() {
    let groups = group_permissions(
        &[
            warning(command("git", vec![], Some("${home}/projects"), vec![])),
            warning(command("osascript", vec![], None, vec![])),
        ],
        &[],
        Platform::MacOs,
    );

    let lines: Vec<Vec<&str>> = groups[0]
        .entries
        .iter()
        .map(|entry| entry.lines.iter().map(|line| line.text.as_str()).collect())
        .collect();
    assert_eq!(
        lines,
        vec![vec!["in ~/projects or a folder inside it"], vec![]]
    );
}

#[test]
fn lists_the_environment_variables_a_command_rule_may_set() {
    let groups = group_permissions(
        &[warning(command(
            "git",
            vec![],
            Some("${home}/projects"),
            vec![
                EnvRule {
                    key: "GIT_AUTHOR_NAME".to_string(),
                    value: ArgvRule::Regex {
                        pattern: "[A-Za-z ]{1,64}".to_string(),
                    },
                },
                EnvRule {
                    key: "LC_ALL".to_string(),
                    value: ArgvRule::Enum {
                        values: vec!["C".to_string(), "en_US.UTF-8".to_string()],
                    },
                },
            ],
        ))],
        &[],
        Platform::MacOs,
    );

    let lines: Vec<&str> = groups[0].entries[0]
        .lines
        .iter()
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(
        lines,
        vec![
            "in ~/projects or a folder inside it",
            "sets GIT_AUTHOR_NAME to text matching /[A-Za-z ]{1,64}/",
            "sets LC_ALL to one of \"C\", \"en_US.UTF-8\"",
        ]
    );
}

/// The lines of a `git` rule with these `timeout-ms-max`,
/// `max-output-bytes` and `max-stdin-bytes` keys.
fn limit_lines(
    timeout_ms_max: Option<u32>,
    max_output_bytes: Option<u64>,
    max_stdin_bytes: Option<u64>,
) -> Vec<String> {
    let permission = Permission::Command {
        binary: "git".to_string(),
        argv: vec![],
        cwd: None,
        env: vec![],
        limits: CommandLimits::of_rule(timeout_ms_max, max_output_bytes, max_stdin_bytes),
    };
    let groups = group_permissions(&[warning(permission)], &[], Platform::MacOs);
    groups[0].entries[0]
        .lines
        .iter()
        .map(|line| line.text.clone())
        .collect()
}

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

#[test]
fn a_rule_without_bounds_gets_no_limits_line() {
    assert!(limit_lines(None, None, None).is_empty());
}

#[test]
fn names_a_timeout_in_its_largest_whole_unit() {
    for (timeout_ms, text) in [
        (1, "limited to 1 ms"),
        (999, "limited to 999 ms"),
        (1_000, "limited to 1 second"),
        (1_500, "limited to 1500 ms"),
        (2_000, "limited to 2 seconds"),
        (59_000, "limited to 59 seconds"),
        (60_000, "limited to 1 minute"),
        (61_000, "limited to 61 seconds"),
        (90_000, "limited to 90 seconds"),
        (120_000, "limited to 2 minutes"),
        (1_799_000, "limited to 1799 seconds"),
    ] {
        assert_eq!(limit_lines(Some(timeout_ms), None, None), [text]);
    }
}

#[test]
fn names_an_output_bound_in_its_largest_whole_unit_per_stream() {
    for (bytes, text) in [
        (1, "limited to 1 byte of output per stream"),
        (1023, "limited to 1023 bytes of output per stream"),
        (KIB, "limited to 1 KiB of output per stream"),
        (1536, "limited to 1536 bytes of output per stream"),
        (MIB, "limited to 1 MiB of output per stream"),
        (32 * MIB, "limited to 32 MiB of output per stream"),
    ] {
        assert_eq!(limit_lines(None, Some(bytes), None), [text]);
    }
}

#[test]
fn names_a_stdin_bound_as_input() {
    assert_eq!(
        limit_lines(None, None, Some(4 * KIB)),
        ["limited to 4 KiB of input"]
    );
    assert_eq!(
        limit_lines(None, None, Some(1)),
        ["limited to 1 byte of input"]
    );
    assert_eq!(
        limit_lines(None, None, Some(1024 * MIB)),
        ["limited to 1 GiB of input"]
    );
}

#[test]
fn joins_the_bounds_of_one_rule_in_one_line() {
    assert_eq!(
        limit_lines(Some(60_000), Some(MIB), Some(4 * KIB)),
        ["limited to 1 minute, 1 MiB of output per stream and 4 KiB of input"]
    );
    assert_eq!(
        limit_lines(Some(60_000), None, Some(4 * KIB)),
        ["limited to 1 minute and 4 KiB of input"]
    );
    assert_eq!(
        limit_lines(None, Some(MIB), Some(4 * KIB)),
        ["limited to 1 MiB of output per stream and 4 KiB of input"]
    );
}

/// A bound at or above the host's own maximum limits nothing the rule
/// would not be limited to anyway.
#[test]
fn leaves_out_a_bound_that_is_no_tighter_than_the_host_ceiling() {
    assert!(limit_lines(Some(30 * 60 * 1000), Some(64 * MIB), None).is_empty());
    assert!(limit_lines(Some(7_200_000), Some(1024 * MIB), None).is_empty());
    assert_eq!(
        limit_lines(Some(60_000), Some(64 * MIB), None),
        ["limited to 1 minute"]
    );
    assert_eq!(
        limit_lines(Some(30 * 60 * 1000), Some(MIB), None),
        ["limited to 1 MiB of output per stream"]
    );
}

#[test]
fn puts_the_limits_line_after_the_folder_and_the_variables() {
    let permission = Permission::Command {
        binary: "git".to_string(),
        argv: vec![],
        cwd: Some("${home}/projects".to_string()),
        env: vec![EnvRule {
            key: "LC_ALL".to_string(),
            value: ArgvRule::Enum {
                values: vec!["C".to_string()],
            },
        }],
        limits: CommandLimits::of_rule(Some(60_000), None, None),
    };

    let groups = group_permissions(&[warning(permission)], &[], Platform::MacOs);

    assert_eq!(
        groups[0].entries[0].lines,
        vec![
            EntryLine {
                text: "in ~/projects or a folder inside it".to_string(),
                tags: vec![],
            },
            EntryLine {
                text: "sets LC_ALL to one of \"C\"".to_string(),
                tags: vec![],
            },
            EntryLine {
                text: "limited to 1 minute".to_string(),
                tags: vec![],
            },
        ]
    );
}

#[test]
fn says_once_that_programs_run_outside_the_sandbox() {
    let groups = group_permissions(
        &[
            warning(command("git", vec![], None, vec![])),
            warning(command("osascript", vec![], None, vec![])),
            notice(Permission::Clipboard),
        ],
        &[],
        Platform::MacOs,
    );

    let notes: Vec<(GroupId, Option<&str>)> =
        groups.iter().map(|group| (group.id, group.note)).collect();
    assert_eq!(
        notes,
        vec![
            (
                GroupId::Programs,
                Some("Each program runs outside the gadget's sandbox, with your rights.")
            ),
            (GroupId::Clipboard, None),
        ]
    );
}

#[test]
fn marks_command_rules_that_accept_arbitrary_arguments_or_values() {
    let rule = |argv: Vec<ArgvRule>, env: Vec<EnvRule>| warning(command("tool", argv, None, env));
    let groups = group_permissions(
        &[
            rule(vec![literal("log"), ArgvRule::AnyString], vec![]),
            rule(
                vec![ArgvRule::Rest {
                    constraint: Box::new(ArgvRule::AnyString),
                }],
                vec![],
            ),
            rule(
                vec![
                    ArgvRule::Regex {
                        pattern: ".*".to_string(),
                    },
                    ArgvRule::PathUnder {
                        root: "${home}".to_string(),
                    },
                ],
                vec![],
            ),
            rule(
                vec![],
                vec![EnvRule {
                    key: "GIT_AUTHOR_NAME".to_string(),
                    value: ArgvRule::AnyString,
                }],
            ),
            rule(
                vec![],
                vec![EnvRule {
                    key: "LC_ALL".to_string(),
                    value: literal("C"),
                }],
            ),
        ],
        &[],
        Platform::MacOs,
    );

    let entries = &groups[0].entries;
    let labels = |tags: &[EntryTag]| tags.iter().map(|tag| tag.label).collect::<Vec<_>>();
    let entry_tags: Vec<Vec<&str>> = entries.iter().map(|e| labels(&e.tags)).collect();
    assert_eq!(
        entry_tags,
        vec![
            vec!["Any arguments"],
            vec!["Any arguments"],
            vec![],
            vec![],
            vec![]
        ]
    );
    // "Any value" belongs to the variable it describes.
    let line_tags: Vec<Vec<Vec<&str>>> = entries
        .iter()
        .map(|e| e.lines.iter().map(|l| labels(&l.tags)).collect())
        .collect();
    assert_eq!(
        line_tags,
        vec![
            vec![],
            vec![],
            vec![],
            vec![vec!["Any value"]],
            vec![vec![]]
        ]
    );
}

#[test]
fn marks_a_group_with_any_broad_entry_as_broad() {
    let groups = group_permissions(
        &[
            warning(Permission::HttpOrigin {
                origin: "*".to_string(),
            }),
            notice(Permission::Clipboard),
        ],
        &[],
        Platform::MacOs,
    );

    let broad = |id: GroupId| groups.iter().find(|g| g.id == id).map(|g| g.broad);
    assert_eq!(broad(GroupId::Network), Some(true));
    assert_eq!(broad(GroupId::Clipboard), Some(false));
}

#[test]
fn a_removed_broad_grant_does_not_make_its_group_broad() {
    let groups = group_permissions(
        &[],
        &[item(
            Permission::HttpOrigin {
                origin: "*".to_string(),
            },
            Severity::Warning,
            Change::Removed,
        )],
        Platform::MacOs,
    );

    assert!(!groups[0].broad);
    assert!(groups[0].entries[0].broad);
}

#[test]
fn puts_paths_for_other_operating_systems_aside() {
    let groups = group_permissions(&zerotier_like(), &[], Platform::MacOs);
    let files = groups
        .iter()
        .find(|group| group.id == GroupId::Files)
        .expect("files group");

    assert_eq!(
        texts(&files.entries),
        vec![
            "read config folder/ZeroTier/One/authtoken.secret",
            "read /Library/Application Support/ZeroTier/One/authtoken.secret",
            "read /var/lib/zerotier-one/authtoken.secret",
        ]
    );
    assert_eq!(
        texts(&files.other_systems),
        vec!["read C:\\ProgramData\\ZeroTier\\One\\authtoken.secret"]
    );
}

#[test]
fn a_group_with_only_paths_of_other_systems_is_still_listed() {
    let groups = group_permissions(&[notice(read("/proc/app/token"))], &[], Platform::MacOs);

    assert_eq!(groups.len(), 1);
    assert!(groups[0].entries.is_empty());
    assert_eq!(groups[0].other_systems.len(), 1);
}

#[test]
fn keeps_changes_and_adds_removed_permissions_to_their_groups() {
    let groups = group_permissions(
        &[item(
            Permission::HttpOrigin {
                origin: "*".to_string(),
            },
            Severity::Warning,
            Change::Added,
        )],
        &[item(
            Permission::Clipboard,
            Severity::Notice,
            Change::Removed,
        )],
        Platform::MacOs,
    );

    let change_of = |id: GroupId| {
        groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.entries[0].change)
    };
    assert_eq!(change_of(GroupId::Network), Some(Change::Added));
    assert_eq!(change_of(GroupId::Clipboard), Some(Change::Removed));
}

#[test]
fn shortens_substitution_variables_to_words_a_user_knows() {
    assert_eq!(shorten_path("${home}/Documents/*"), "~/Documents/*");
    assert_eq!(
        shorten_path("${xdg-config}/app/config.toml"),
        "config folder/app/config.toml"
    );
    assert_eq!(shorten_path("${xdg-data}/app"), "data folder/app");
    assert_eq!(
        shorten_path("${gadget-data}/cache"),
        "the gadget's data/cache"
    );
    assert_eq!(
        shorten_path("${gadget-archive}/run.sh"),
        "the gadget's package/run.sh"
    );
    assert_eq!(shorten_path("/tmp/*"), "/tmp/*");
}

#[test]
fn recognizes_windows_paths_everywhere_but_on_windows() {
    assert!(is_for_other_system("C:\\ProgramData\\x", Platform::MacOs));
    assert!(is_for_other_system("C:\\ProgramData\\x", Platform::Linux));
    assert!(!is_for_other_system(
        "C:\\ProgramData\\x",
        Platform::Windows
    ));
}

#[test]
fn recognizes_macos_only_and_linux_only_locations() {
    assert!(is_for_other_system(
        "/Library/Application Support/x",
        Platform::Linux
    ));
    assert!(!is_for_other_system(
        "/Library/Application Support/x",
        Platform::MacOs
    ));
    assert!(is_for_other_system("${home}/Library/x", Platform::Windows));
    assert!(is_for_other_system("/proc/x", Platform::MacOs));
    assert!(is_for_other_system("/sys/x", Platform::MacOs));
    assert!(is_for_other_system("/run/x", Platform::MacOs));
    assert!(!is_for_other_system("/proc/x", Platform::Linux));
}

// `/etc`, `/var` and `/usr/share` exist on macOS (`/etc` and `/var`
// are links into `/private`), so a read grant there is live and the
// review has to show it.
#[test]
fn locations_that_exist_on_macos_and_linux_are_not_set_aside_there() {
    for pattern in ["/etc/hosts", "/etc/**", "/var/lib/x", "/usr/share/x"] {
        assert!(!is_for_other_system(pattern, Platform::MacOs), "{pattern}");
        assert!(!is_for_other_system(pattern, Platform::Linux), "{pattern}");
        assert!(is_for_other_system(pattern, Platform::Windows), "{pattern}");
    }
}

// A backslash is a literal character in a pattern on macOS and Linux,
// so only a drive path marks a Windows pattern.
#[test]
fn only_a_drive_path_sets_a_backslash_pattern_aside() {
    assert!(is_for_other_system("C:\\Users\\x", Platform::MacOs));
    assert!(is_for_other_system("d:/data", Platform::Linux));
    assert!(!is_for_other_system("C:\\Users\\x", Platform::Windows));
    assert!(!is_for_other_system("${home}/.ss\\h/**", Platform::Linux));
    assert!(!is_for_other_system("${home}/.ss\\h/**", Platform::MacOs));
}

#[test]
fn treats_paths_that_work_everywhere_as_current() {
    assert!(!is_for_other_system("${home}/.config/x", Platform::MacOs));
    assert!(!is_for_other_system("/tmp/x", Platform::Linux));
}

#[test]
fn summarizes_what_a_new_version_adds_and_drops() {
    let summary = change_summary(
        &[
            item(
                Permission::HttpOrigin {
                    origin: "*".to_string(),
                },
                Severity::Warning,
                Change::Added,
            ),
            item(Permission::PathResolver, Severity::Info, Change::Unchanged),
        ],
        &[item(
            Permission::Clipboard,
            Severity::Notice,
            Change::Removed,
        )],
        Platform::MacOs,
    );

    assert_eq!(
        summary,
        ChangeSummary {
            adds: vec!["any website".to_string()],
            drops: vec!["put text, files or images on the clipboard".to_string()],
        }
    );
}

#[test]
fn describes_every_argument_constraint() {
    assert_eq!(describe_argv(&literal("status")), "\"status\"");
    assert_eq!(
        describe_argv(&ArgvRule::Enum {
            values: vec!["log".to_string(), "diff".to_string()]
        }),
        "one of \"log\", \"diff\""
    );
    assert_eq!(
        describe_argv(&ArgvRule::Glob {
            pattern: "*.md".to_string()
        }),
        "text matching *.md"
    );
    assert_eq!(
        describe_argv(&ArgvRule::Regex {
            pattern: "^[0-9]+$".to_string()
        }),
        "text matching /^[0-9]+$/"
    );
    assert_eq!(
        describe_argv(&ArgvRule::PathUnder {
            root: "${home}".to_string()
        }),
        "a path inside ~"
    );
    assert_eq!(describe_argv(&ArgvRule::AnyString), "any text");
    assert_eq!(
        describe_argv(&ArgvRule::Rest {
            constraint: Box::new(ArgvRule::AnyString)
        }),
        "any number of: any text"
    );
}

/// ADR 0021: what the review shows bounds what a command grant can
/// do. A manifest rule with a working directory, a declared variable
/// and an open argument reaches the screen with all three spelled out
/// and tagged, whatever the manifest wording.
#[test]
fn a_manifest_command_rule_reaches_the_review_text_with_cwd_env_and_open_arguments() {
    let manifest = Manifest::parse(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.20"

            [[permissions.command]]
            binary = "git"
            cwd = "${home}/projects"
            argv = [{ kind = "literal", value = "log" }, { kind = "any-string" }]

            [permissions.command.env]
            GIT_AUTHOR_NAME = { kind = "any-string" }
            "#,
    )
    .expect("test manifest parses");
    let review = build_review(
        &manifest,
        std::path::Path::new("/tmp/weather.torchsnap"),
        None,
        &InstallDecision::Fresh,
    );

    let groups = group_permissions(
        &review.permissions,
        &review.removed_permissions,
        Platform::MacOs,
    );

    let programs = &groups[0];
    assert_eq!(programs.id, GroupId::Programs);
    assert!(programs.broad);
    let entry = &programs.entries[0];
    assert_eq!(entry.text, "git");
    assert_eq!(entry.detail.as_deref(), Some("with \"log\", any text"));
    assert_eq!(entry.tags, vec![ANY_ARGUMENTS]);
    assert_eq!(entry.lines[0].text, "in ~/projects or a folder inside it");
    assert_eq!(entry.lines[1].text, "sets GIT_AUTHOR_NAME to any text");
    assert_eq!(entry.lines[1].tags, vec![ANY_VALUE]);
}
