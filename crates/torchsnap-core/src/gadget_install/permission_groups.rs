// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Permission grants grouped by what they touch, in the words the
//! install review and the gadget cards show.
//!
//! Ported from `src/settings/install/permissionModel.ts` at 08644bdb.
//!
//! The review lists every grant separately. For people the question is
//! what a gadget touches, so grants are grouped: programs it runs,
//! network it reaches, files it reads or opens, links it opens, the
//! clipboard, and data that stays its own. A group counts as broad when
//! any of its grants is.
//!
//! Manifests often list a path for every operating system (a token file
//! on macOS, Linux and Windows). Paths that cannot apply to the current
//! system are set aside, so the list shows what the gadget can actually
//! reach here.
//!
//! The wording is the binding half of ADR 0066: the review describes a
//! command rule's working directory and variables as written, so what a
//! person reads bounds what the rule allows.

use super::review::{
    ArgvRule, Change, CommandLimits, Permission, PermissionItem, PrivatePlace, Severity,
    private_place,
};
use crate::paths::is_windows_drive_path;

/// The operating system a review is shown on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

impl Platform {
    /// The system this build runs on.
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::MacOs
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupId {
    Programs,
    Network,
    Files,
    Links,
    Clipboard,
    OwnData,
    Interface,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryTag {
    pub label: &'static str,
    pub hint: &'static str,
}

/// One further condition of a command rule, shown on its own line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryLine {
    pub text: String,
    /// Labels that call out what this line leaves to the gadget.
    pub tags: Vec<EntryTag>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupEntry {
    pub text: String,
    pub detail: Option<String>,
    pub lines: Vec<EntryLine>,
    /// Labels that call out what the entry's own line leaves to the gadget.
    pub tags: Vec<EntryTag>,
    pub change: Change,
    pub broad: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionGroup {
    pub id: GroupId,
    pub title: &'static str,
    /// Iconify name of the group's icon.
    pub icon: &'static str,
    /// One sentence about every entry of the group.
    pub note: Option<&'static str>,
    pub broad: bool,
    pub entries: Vec<GroupEntry>,
    /// Entries that only apply on another operating system.
    pub other_systems: Vec<GroupEntry>,
}

/// What the review says about a group, in display order. The review
/// describes every command grant the same way and names no programs:
/// what a program does with its arguments and configuration is not
/// something the review can judge.
const GROUPS: [(GroupId, &str, &str, Option<&str>); 7] = [
    (
        GroupId::Programs,
        "Runs programs",
        "heroicons:command-line",
        Some("Each program runs outside the gadget's sandbox, with your rights."),
    ),
    (GroupId::Network, "Network", "heroicons:globe-alt", None),
    (GroupId::Files, "Files", "heroicons:document", None),
    (GroupId::Links, "Opens links", "heroicons:link", None),
    (GroupId::Clipboard, "Clipboard", "heroicons:clipboard", None),
    (GroupId::OwnData, "Own data", "heroicons:circle-stack", None),
    (
        GroupId::Interface,
        "Shows content in the launcher",
        "heroicons:rectangle-stack",
        None,
    ),
];

/// Group `items` and the grants a new version `removed`, for `platform`.
/// Groups without entries are left out.
pub fn group_permissions(
    items: &[PermissionItem],
    removed: &[PermissionItem],
    platform: Platform,
) -> Vec<PermissionGroup> {
    let mut groups: Vec<PermissionGroup> = GROUPS
        .iter()
        .map(|&(id, title, icon, note)| PermissionGroup {
            id,
            title,
            icon,
            note,
            broad: false,
            entries: Vec::new(),
            other_systems: Vec::new(),
        })
        .collect();

    for item in items.iter().chain(removed) {
        let Described { group, entry, path } = describe(item);
        let slot = groups
            .iter_mut()
            .find(|candidate| candidate.id == group)
            .expect("every group id is listed in GROUPS");
        slot.broad |= entry.broad && item.change != Change::Removed;
        match path {
            Some(path) if is_for_other_system(path, platform) => slot.other_systems.push(entry),
            _ => slot.entries.push(entry),
        }
    }

    groups.retain(|group| !group.entries.is_empty() || !group.other_systems.is_empty());
    groups
}

const ANY_ARGUMENTS: EntryTag = EntryTag {
    label: "Any arguments",
    hint: "The gadget can pass this program arguments of its choosing, so it can make the program do anything those arguments allow.",
};

const ANY_VALUE: EntryTag = EntryTag {
    label: "Any value",
    hint: "The gadget can set this variable to a value of its choosing.",
};

/// Whether a constraint takes any text, alone or for every remaining argument.
fn accepts_any_text(rule: &ArgvRule) -> bool {
    match rule {
        ArgvRule::AnyString => true,
        ArgvRule::Rest { constraint } => accepts_any_text(constraint),
        _ => false,
    }
}

struct Described<'a> {
    group: GroupId,
    entry: GroupEntry,
    /// The path pattern of a grant that names one, to set aside paths of
    /// other systems.
    path: Option<&'a str>,
}

/// The entry of a grant with nothing but a sentence.
/// The SQL database grant: as it reads for the default bound, with the
/// bound when the gadget asks for another.
fn database_text(max_bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    if max_bytes == torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES {
        return "its own database".to_owned();
    }
    let size = if max_bytes.is_multiple_of(GIB) {
        format!("{} GiB", max_bytes / GIB)
    } else if max_bytes.is_multiple_of(MIB) {
        format!("{} MiB", max_bytes / MIB)
    } else {
        format!("{} KiB", max_bytes / KIB)
    };
    format!("its own database of up to {size}")
}

fn plain(item: &PermissionItem, text: impl Into<String>) -> GroupEntry {
    GroupEntry {
        text: text.into(),
        detail: None,
        lines: Vec::new(),
        tags: Vec::new(),
        change: item.change,
        broad: item.severity == Severity::Warning,
    }
}

/// `value` in the largest unit that divides it evenly, or in `bytes`.
fn size_text(value: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    let (count, unit) = if value.is_multiple_of(GIB) {
        (value / GIB, "GiB")
    } else if value.is_multiple_of(MIB) {
        (value / MIB, "MiB")
    } else if value.is_multiple_of(KIB) {
        (value / KIB, "KiB")
    } else if value == 1 {
        return "1 byte".to_owned();
    } else {
        (value, "bytes")
    };
    format!("{count} {unit}")
}

/// `ms` in whole minutes or whole seconds when it is a multiple of
/// either, else in milliseconds.
fn duration_text(ms: u64) -> String {
    let (count, unit) = if ms.is_multiple_of(60_000) {
        (ms / 60_000, "minute")
    } else if ms.is_multiple_of(1_000) {
        (ms / 1_000, "second")
    } else {
        return format!("{ms} ms");
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}

/// The one line naming the limits of a command rule that are tighter
/// than the host's own, `None` when the rule limits nothing beyond them.
fn limits_text(limits: &CommandLimits) -> Option<String> {
    let mut parts = Vec::new();
    if limits.timeout_ms < crate::caps::timeout_ceiling_ms(None) {
        parts.push(duration_text(limits.timeout_ms));
    }
    if limits.output_bytes < crate::caps::output_ceiling_bytes(None) {
        parts.push(format!(
            "{} of output per stream",
            size_text(limits.output_bytes)
        ));
    }
    if let Some(stdin_bytes) = limits.stdin_bytes {
        parts.push(format!("{} of input", size_text(stdin_bytes)));
    }
    let last = parts.pop()?;
    if parts.is_empty() {
        return Some(format!("limited to {last}"));
    }
    Some(format!("limited to {} and {last}", parts.join(", ")))
}

/// Where one grant belongs and how it reads.
fn describe(item: &PermissionItem) -> Described<'_> {
    let (group, entry, path) = match &item.permission {
        Permission::Command {
            binary,
            argv,
            cwd,
            env,
            limits,
        } => {
            let detail = if argv.is_empty() {
                "without arguments".to_string()
            } else {
                let rules: Vec<String> = argv.iter().map(describe_argv).collect();
                format!("with {}", rules.join(", "))
            };
            let mut lines = Vec::new();
            if let Some(cwd) = cwd {
                lines.push(EntryLine {
                    text: format!("in {} or a folder inside it", shorten_path(cwd)),
                    tags: Vec::new(),
                });
            }
            for rule in env {
                lines.push(EntryLine {
                    text: format!("sets {} to {}", rule.key, describe_argv(&rule.value)),
                    tags: if accepts_any_text(&rule.value) {
                        vec![ANY_VALUE]
                    } else {
                        Vec::new()
                    },
                });
            }
            if let Some(text) = limits_text(limits) {
                lines.push(EntryLine {
                    text,
                    tags: Vec::new(),
                });
            }
            let entry = GroupEntry {
                detail: Some(detail),
                lines,
                tags: if argv.iter().any(accepts_any_text) {
                    vec![ANY_ARGUMENTS]
                } else {
                    Vec::new()
                },
                ..plain(item, binary)
            };
            (GroupId::Programs, entry, None)
        }
        Permission::HttpOrigin { origin } => {
            let text = match (origin.as_str(), private_place(origin)) {
                ("*", _) => "any website".to_string(),
                (_, Some(PrivatePlace::ThisMachine)) => format!("{origin} on this Mac"),
                (_, Some(PrivatePlace::LocalNetwork)) => {
                    format!("{origin} on your local network")
                }
                (_, None) => origin.clone(),
            };
            (GroupId::Network, plain(item, text), None)
        }
        Permission::HttpLocalNetwork { origin } => (
            GroupId::Network,
            plain(item, format!("{origin} on your local network")),
            None,
        ),
        Permission::OpenerOpenPath => (GroupId::Files, plain(item, "open files and folders"), None),
        Permission::OpenerRevealPath => (
            GroupId::Files,
            plain(item, "show files in the file manager"),
            None,
        ),
        Permission::FilesystemRead { pattern } => (
            GroupId::Files,
            plain(item, format!("read {}", shorten_path(pattern))),
            Some(pattern.as_str()),
        ),
        Permission::OpenerScheme { scheme } => (
            GroupId::Links,
            plain(item, format!("{scheme}: links")),
            None,
        ),
        Permission::Clipboard => (
            GroupId::Clipboard,
            plain(item, "copy text to the clipboard"),
            None,
        ),
        Permission::WebsiteMetadata => (
            GroupId::Network,
            plain(item, "website titles and icons"),
            None,
        ),
        Permission::Settings => (GroupId::OwnData, plain(item, "its own settings"), None),
        Permission::Frecency => (
            GroupId::OwnData,
            plain(item, "which results you pick most often"),
            None,
        ),
        Permission::SqlStorage { max_bytes } => (
            GroupId::OwnData,
            plain(item, database_text(*max_bytes)),
            None,
        ),
        Permission::IconCache => (GroupId::OwnData, plain(item, "the app icon cache"), None),
        Permission::PathResolver => (
            GroupId::OwnData,
            plain(item, "standard folder locations"),
            None,
        ),
        Permission::InlineView => (
            GroupId::Interface,
            plain(
                item,
                "an answer above the results, without you asking for the gadget",
            ),
            None,
        ),
    };
    Described { group, entry, path }
}

const PATH_WORDS: [(&str, &str); 5] = [
    ("${home}", "~"),
    ("${xdg-config}", "config folder"),
    ("${xdg-data}", "data folder"),
    ("${gadget-data}", "the gadget's data"),
    ("${gadget-archive}", "the gadget's package"),
];

/// Replace substitution variables with words a user knows.
pub fn shorten_path(pattern: &str) -> String {
    PATH_WORDS
        .iter()
        .fold(pattern.to_string(), |text, (variable, word)| {
            text.replace(variable, word)
        })
}

const MACOS_ONLY: [&str; 4] = [
    "/Library/",
    "/Applications/",
    "/System/",
    "${home}/Library/",
];
const LINUX_ONLY: [&str; 3] = ["/proc/", "/sys/", "/run/"];
/// Directories that exist on macOS and Linux and not on Windows. A grant
/// below them is live on macOS (`/etc` and `/var` are links into
/// `/private`), so the review lists it with the rest.
const UNIX_ONLY: [&str; 3] = ["/var/lib/", "/etc/", "/usr/share/"];

/// Whether a path pattern can only exist on another operating system.
///
/// The decision rests on the text of the pattern alone. A prefix is
/// foreign only where no such directory is expected: a Linux user who
/// created `~/Library` can still read there while the review sets
/// `${home}/Library/` grants aside.
pub fn is_for_other_system(pattern: &str, platform: Platform) -> bool {
    // A backslash is an ordinary character in a pattern on macOS and
    // Linux, so only a drive letter marks a Windows pattern.
    if is_windows_drive_path(pattern) {
        return platform != Platform::Windows;
    }
    if MACOS_ONLY.iter().any(|prefix| pattern.starts_with(prefix)) {
        return platform != Platform::MacOs;
    }
    if LINUX_ONLY.iter().any(|prefix| pattern.starts_with(prefix)) {
        return platform != Platform::Linux;
    }
    if UNIX_ONLY.iter().any(|prefix| pattern.starts_with(prefix)) {
        return platform == Platform::Windows;
    }
    false
}

/// What a replacing version asks for that the installed one did not, and
/// the reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSummary {
    pub adds: Vec<String>,
    pub drops: Vec<String>,
}

pub fn change_summary(items: &[PermissionItem], removed: &[PermissionItem]) -> ChangeSummary {
    ChangeSummary {
        adds: items
            .iter()
            .filter(|item| item.change == Change::Added)
            .map(|item| describe(item).entry.text)
            .collect(),
        drops: removed
            .iter()
            .map(|item| describe(item).entry.text)
            .collect(),
    }
}

/// One argument position of a command rule, in words.
pub fn describe_argv(rule: &ArgvRule) -> String {
    match rule {
        ArgvRule::Literal { value } => format!("\"{value}\""),
        ArgvRule::Enum { values } => {
            let quoted: Vec<String> = values.iter().map(|value| format!("\"{value}\"")).collect();
            format!("one of {}", quoted.join(", "))
        }
        ArgvRule::Glob { pattern } => format!("text matching {pattern}"),
        ArgvRule::Regex { pattern } => format!("text matching /{pattern}/"),
        ArgvRule::PathUnder { root } => format!("a path inside {}", shorten_path(root)),
        ArgvRule::AnyString => "any text".to_string(),
        ArgvRule::Rest { constraint } => format!("any number of: {}", describe_argv(constraint)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadget_install::decision::InstallDecision;
    use crate::gadget_install::review::{EnvRule, build_review};
    use crate::wasm::manifest::Manifest;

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

    fn command(
        binary: &str,
        argv: Vec<ArgvRule>,
        cwd: Option<&str>,
        env: Vec<EnvRule>,
    ) -> Permission {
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
            info(Permission::Settings),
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
                info(Permission::Settings),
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
                info(Permission::Frecency),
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
                ("open files and folders".to_string(), None),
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
            vec![("copy text to the clipboard".to_string(), None)]
        );
        assert_eq!(
            by_group(GroupId::OwnData),
            vec![("which results you pick most often".to_string(), None)]
        );
    }

    #[test]
    fn describes_the_inline_view_in_its_own_group_after_the_others() {
        let groups = group_permissions(
            &[
                info(Permission::Settings),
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
                info(Permission::IconCache),
                info(Permission::PathResolver),
                info(Permission::SqlStorage {
                    max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                }),
                info(Permission::Settings),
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
                "its own settings"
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
        let rule =
            |argv: Vec<ArgvRule>, env: Vec<EnvRule>| warning(command("tool", argv, None, env));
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
                item(Permission::Settings, Severity::Info, Change::Unchanged),
            ],
            &[item(
                Permission::Clipboard,
                Severity::Notice,
                Change::Removed,
            )],
        );

        assert_eq!(
            summary,
            ChangeSummary {
                adds: vec!["any website".to_string()],
                drops: vec!["copy text to the clipboard".to_string()],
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

    /// ADR 0066: what the review shows bounds what a command grant can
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
}
