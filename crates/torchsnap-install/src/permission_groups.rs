// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Permission grants grouped by what they touch, in the words the
//! install review and the gadget cards show.
//!
//! The review lists every grant separately. For people the question is
//! what a gadget touches, so grants are grouped: programs it runs,
//! network it reaches, files it reads or opens, links it opens, the
//! clipboard, data that stays its own, what it shows in the launcher and
//! which of Torchsnap's own commands it runs. A group counts as broad when
//! any of its grants is.
//!
//! Manifests often list a path for every operating system (a token file
//! on macOS, Linux and Windows). Paths that cannot apply to the current
//! system are set aside, so the list shows what the gadget can actually
//! reach here.
//!
//! The wording is the binding half of ADR 44: the review describes a
//! command rule's working directory and variables as written, so what a
//! person reads bounds what the rule allows.

use torchsnap_gadget_manifest::permissions::{AppCommand, LaunchableKind, SystemAction};

use super::review::{
    ArgvRule, Change, CommandLimits, Permission, PermissionItem, PrivatePlace, Severity,
    private_place,
};
pub use torchsnap_base::paths::{Platform, is_for_other_system};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupId {
    Programs,
    Network,
    Files,
    Links,
    Clipboard,
    OwnData,
    Interface,
    App,
    Computer,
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
const GROUPS: [(GroupId, &str, &str, Option<&str>); 9] = [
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
    (
        GroupId::App,
        "Controls Torchsnap",
        "heroicons:cog-6-tooth",
        None,
    ),
    (
        GroupId::Computer,
        "Controls your computer",
        "heroicons:computer-desktop",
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
        let Described { group, entry, path } = describe(item, platform);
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

/// The SQL database grant: as it reads for the default bound, with the
/// bound when the gadget asks for another.
fn database_text(max_bytes: u64) -> String {
    if max_bytes == torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES {
        return "its own database".to_owned();
    }
    format!("its own database of up to {}", size_text(max_bytes))
}

/// The entry of a grant with nothing but a sentence.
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
    if limits.timeout_ms < torchsnap_gadget_services::caps::timeout_ceiling_ms(None) {
        parts.push(duration_text(limits.timeout_ms));
    }
    if limits.output_bytes < torchsnap_gadget_services::caps::output_ceiling_bytes(None) {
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
fn describe(item: &PermissionItem, platform: Platform) -> Described<'_> {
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
                (_, Some(PrivatePlace::ThisMachine)) => match platform {
                    Platform::MacOs => format!("{origin} on this Mac"),
                    Platform::Linux | Platform::Windows => format!("{origin} on this computer"),
                },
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
        Permission::OpenerOpenPath => (
            GroupId::Files,
            plain(item, "open any file and start any app"),
            None,
        ),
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
        Permission::FilesystemPick => (
            GroupId::Files,
            plain(item, "Can read files you choose"),
            None,
        ),
        Permission::OpenerScheme { scheme } => (
            GroupId::Links,
            plain(item, format!("{scheme}: links")),
            None,
        ),
        Permission::Clipboard => (
            GroupId::Clipboard,
            plain(item, "put text, files or images on the clipboard"),
            None,
        ),
        Permission::ClipboardWatch => {
            let entry = GroupEntry {
                detail: Some("Also while the launcher is closed.".to_owned()),
                ..plain(item, "read everything you copy, in any app")
            };
            (GroupId::Clipboard, entry, None)
        }
        Permission::WebsiteMetadata => (
            GroupId::Network,
            plain(item, "website titles and icons"),
            None,
        ),
        Permission::SqlStorage { max_bytes } => (
            GroupId::OwnData,
            plain(item, database_text(*max_bytes)),
            None,
        ),
        Permission::AppIcons => (GroupId::OwnData, plain(item, "the app icon cache"), None),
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
        Permission::AppCommand(command) => {
            let text = match command {
                AppCommand::Quit => "quit Torchsnap",
                AppCommand::OpenSettings => "open the settings",
                AppCommand::CheckForUpdates => "check for a new version",
                AppCommand::OpenDeveloperTools => "open the developer tools",
            };
            (GroupId::App, plain(item, text), None)
        }
        Permission::SystemAction(action) => {
            let text = match action {
                SystemAction::LockScreen => "lock the screen",
                SystemAction::Sleep => "put the computer to sleep",
                SystemAction::Restart => "restart the computer",
                SystemAction::ShutDown => "shut the computer down",
                SystemAction::LogOut => "log you out",
                SystemAction::EmptyTrash => "empty the trash",
                SystemAction::StartScreenSaver => "start the screen saver",
                SystemAction::EjectDisc => "eject a disc",
            };
            (GroupId::Computer, plain(item, text), None)
        }
        Permission::DarkMode => (
            GroupId::Computer,
            plain(item, "read and change dark mode"),
            None,
        ),
        Permission::Launchables(kind) => {
            let text = match kind {
                LaunchableKind::Application => "see which applications are installed and open them",
                LaunchableKind::SettingsPane => {
                    "see the pages of the system settings and open them"
                }
            };
            (GroupId::Computer, plain(item, text), None)
        }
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

/// What a replacing version asks for that the installed one did not, and
/// the reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSummary {
    pub adds: Vec<String>,
    pub drops: Vec<String>,
}

pub fn change_summary(
    items: &[PermissionItem],
    removed: &[PermissionItem],
    platform: Platform,
) -> ChangeSummary {
    ChangeSummary {
        adds: items
            .iter()
            .filter(|item| item.change == Change::Added)
            .map(|item| describe(item, platform).entry.text)
            .collect(),
        drops: removed
            .iter()
            .map(|item| describe(item, platform).entry.text)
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
#[path = "permission_groups_tests.rs"]
mod tests;
