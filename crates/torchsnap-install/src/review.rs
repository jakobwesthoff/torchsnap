// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the user sees before confirming an install.
//!
//! The review lists every permission the incoming gadget declares, one
//! item per grant (each HTTP origin, each filesystem pattern, each
//! command rule and so on), with a severity for highlighting. On a
//! replace, each item also says whether the installed version already
//! had it, and grants the new version drops are listed separately.
//! Wording is left to the install review window; this module fixes the
//! structure.

use std::path::Path;

use super::decision::{InstallDecision, VersionRelation};
use super::provenance::Provenance;
use torchsnap_gadget_manifest::permissions::{AppCommand, LaunchableKind, SystemAction};
use torchsnap_gadget_manifest::{ArgvConstraint, GadgetId, Manifest, PermissionsDef};

// =========================================================
// Permissions
// =========================================================

/// A single grant a gadget asks for. Change detection between versions
/// goes through `covers` and `same_grant`: equal grants are the same
/// grant, and a bounded grant (a database, a command rule's limits) is
/// already allowed when the installed bound is at least as large.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Permission {
    /// Run `binary` with arguments matching `argv`, in `cwd` (the
    /// rule's root, unresolved) or a directory below it, within `limits`.
    Command {
        binary: String,
        argv: Vec<ArgvRule>,
        cwd: Option<String>,
        env: Vec<EnvRule>,
        limits: CommandLimits,
    },
    HttpOrigin {
        origin: String,
    },
    /// An origin whose name may resolve to an address on the local
    /// network (`local-network`). Also listed as an `HttpOrigin`.
    HttpLocalNetwork {
        origin: String,
    },
    OpenerOpenPath,
    OpenerScheme {
        scheme: String,
    },
    OpenerRevealPath,
    FilesystemRead {
        pattern: String,
    },
    /// Asking the user for a file and reading the one they choose.
    FilesystemPick,
    Clipboard,
    /// Hearing of every copy the user makes, with its content.
    ClipboardWatch,
    WebsiteMetadata,
    /// Its own database, which may grow to `max_bytes`.
    SqlStorage {
        max_bytes: u64,
    },
    AppIcons,
    PathResolver,
    InlineView,
    /// One of the app's own commands.
    AppCommand(AppCommand),
    SystemAction(SystemAction),
    DarkMode,
    /// Listing and opening one kind of launchable.
    Launchables(LaunchableKind),
}

/// What a call of a command rule can get at most: the rule's bounds cut
/// to the host's own maximum, so a bound above the maximum reads as the
/// maximum, as the host enforces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLimits {
    /// The longest a command may run.
    pub timeout_ms: u64,
    /// The most output a command may keep per stream (stdout and stderr).
    pub output_bytes: u64,
    /// The most input a call may send, `None` when the rule sets no bound.
    pub stdin_bytes: Option<u64>,
}

impl CommandLimits {
    /// The limits of a rule with these `timeout-ms-max`,
    /// `max-output-bytes` and `max-stdin-bytes` keys.
    pub fn of_rule(
        timeout_ms_max: Option<u32>,
        max_output_bytes: Option<u64>,
        max_stdin_bytes: Option<u64>,
    ) -> Self {
        Self {
            timeout_ms: torchsnap_gadget_services::caps::timeout_ceiling_ms(timeout_ms_max),
            output_bytes: torchsnap_gadget_services::caps::output_ceiling_bytes(max_output_bytes),
            stdin_bytes: max_stdin_bytes,
        }
    }

    /// Whether every limit is at most the one of `installed`, a missing
    /// stdin bound being larger than any.
    fn within(&self, installed: &CommandLimits) -> bool {
        let stdin_within = match (self.stdin_bytes, installed.stdin_bytes) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(asked), Some(allowed)) => asked <= allowed,
        };
        self.timeout_ms <= installed.timeout_ms
            && self.output_bytes <= installed.output_bytes
            && stdin_within
    }
}

/// An environment variable a command rule lets a call set, with the
/// constraint its value must meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvRule {
    pub key: String,
    pub value: ArgvRule,
}

/// Mirror of `ArgvConstraint` the review owns, so the review's shape
/// does not follow the manifest format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgvRule {
    Literal { value: String },
    Enum { values: Vec<String> },
    Glob { pattern: String },
    Regex { pattern: String },
    PathUnder { root: String },
    AnyString,
    Rest { constraint: Box<ArgvRule> },
}

impl From<&ArgvConstraint> for ArgvRule {
    fn from(constraint: &ArgvConstraint) -> Self {
        match constraint {
            ArgvConstraint::Literal { value } => ArgvRule::Literal {
                value: value.clone(),
            },
            ArgvConstraint::Enum { values } => ArgvRule::Enum {
                values: values.clone(),
            },
            ArgvConstraint::Glob { pattern } => ArgvRule::Glob {
                pattern: pattern.clone(),
            },
            ArgvConstraint::Regex { pattern } => ArgvRule::Regex {
                pattern: pattern.clone(),
            },
            ArgvConstraint::PathUnder { root } => ArgvRule::PathUnder { root: root.clone() },
            ArgvConstraint::AnyString => ArgvRule::AnyString,
            ArgvConstraint::Rest { constraint } => ArgvRule::Rest {
                constraint: Box::new(ArgvRule::from(constraint.as_ref())),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Notice,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Unchanged,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionItem {
    pub permission: Permission,
    pub severity: Severity,
    pub change: Change,
}

/// Every grant in `manifest`, in display order: the broad ones
/// (processes, network, opening paths) first.
fn permissions_of(manifest: &Manifest) -> Vec<Permission> {
    declared_permissions(manifest.permissions.as_ref(), database_bytes(manifest))
}

/// The bound of the SQL database `manifest` declares, if it declares one.
pub fn database_bytes(manifest: &Manifest) -> Option<u64> {
    manifest
        .storage
        .as_ref()
        .and_then(|storage| storage.sql.as_ref())
        .map(|sql| sql.database_bytes())
}

/// Every grant of the gadget, in display order. `database_bytes` is the
/// bound of the gadget's SQL database when it declares `[storage.sql]`,
/// which is the grant for the database with or without a `[permissions]`
/// table; the default bound applies when the table does not name one.
fn declared_permissions(
    declared: Option<&PermissionsDef>,
    database_bytes: Option<u64>,
) -> Vec<Permission> {
    let mut permissions = Vec::new();
    if let Some(declared) = declared {
        parametric_permissions(declared, &mut permissions);
    }

    let flag = |pick: fn(&PermissionsDef) -> bool| declared.is_some_and(pick);
    let flags = [
        (flag(|d| d.clipboard), Permission::Clipboard),
        (flag(|d| d.clipboard_watch), Permission::ClipboardWatch),
        (flag(|d| d.website_metadata), Permission::WebsiteMetadata),
        (
            database_bytes.is_some(),
            Permission::SqlStorage {
                max_bytes: database_bytes
                    .unwrap_or(torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES),
            },
        ),
        (flag(|d| d.app_icons), Permission::AppIcons),
        (flag(|d| d.path_resolver), Permission::PathResolver),
        (flag(|d| d.inline_view), Permission::InlineView),
    ];
    permissions.extend(
        flags
            .into_iter()
            .filter_map(|(granted, permission)| granted.then_some(permission)),
    );
    permissions.extend(
        declared
            .into_iter()
            .flat_map(|declared| &declared.app_commands)
            .map(|command| Permission::AppCommand(*command)),
    );
    permissions.extend(
        declared
            .into_iter()
            .flat_map(|declared| &declared.system_actions)
            .map(|action| Permission::SystemAction(*action)),
    );
    if flag(|d| d.dark_mode) {
        permissions.push(Permission::DarkMode);
    }
    permissions.extend(
        declared
            .into_iter()
            .flat_map(|declared| &declared.launchables)
            .map(|kind| Permission::Launchables(*kind)),
    );

    permissions
}

/// The grants that carry a rule: command rules, HTTP origins, opener
/// schemes and what the gadget may read from the disk.
fn parametric_permissions(declared: &PermissionsDef, permissions: &mut Vec<Permission>) {
    for rule in &declared.command {
        permissions.push(Permission::Command {
            binary: rule.binary.clone(),
            argv: rule.argv.iter().map(ArgvRule::from).collect(),
            cwd: rule.cwd.clone(),
            env: rule
                .env
                .iter()
                .map(|(key, constraint)| EnvRule {
                    key: key.clone(),
                    value: ArgvRule::from(constraint),
                })
                .collect(),
            limits: CommandLimits::of_rule(
                rule.timeout_ms_max,
                rule.max_output_bytes,
                rule.max_stdin_bytes,
            ),
        });
    }
    if let Some(http) = &declared.http {
        for origin in &http.origins {
            permissions.push(Permission::HttpOrigin {
                origin: origin.clone(),
            });
        }
        for origin in http.local_network.iter().flatten() {
            permissions.push(Permission::HttpLocalNetwork {
                origin: origin.clone(),
            });
        }
    }
    if let Some(opener) = &declared.opener {
        if opener.open_path {
            permissions.push(Permission::OpenerOpenPath);
        }
        for scheme in &opener.schemes {
            permissions.push(Permission::OpenerScheme {
                scheme: scheme.clone(),
            });
        }
        if opener.reveal_path {
            permissions.push(Permission::OpenerRevealPath);
        }
    }
    if let Some(filesystem) = &declared.filesystem {
        for pattern in &filesystem.read {
            permissions.push(Permission::FilesystemRead {
                pattern: pattern.clone(),
            });
        }
        if filesystem.pick {
            permissions.push(Permission::FilesystemPick);
        }
    }
}

/// Where an HTTP origin points when it names a private destination
/// itself: `localhost` or a private IP literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivatePlace {
    /// `localhost` or a loopback address.
    ThisMachine,
    /// Any other private address.
    LocalNetwork,
}

/// The private destination `origin` names, if any. Names other than
/// `localhost` say nothing about where they point.
pub fn private_place(origin: &str) -> Option<PrivatePlace> {
    let url = url::Url::parse(origin).ok()?;
    let ip = match url.host()? {
        url::Host::Domain(name) => {
            return (name == "localhost").then_some(PrivatePlace::ThisMachine);
        }
        url::Host::Ipv4(ip) => std::net::IpAddr::V4(ip),
        url::Host::Ipv6(ip) => std::net::IpAddr::V6(ip),
    }
    .to_canonical();
    if ip.is_loopback() {
        Some(PrivatePlace::ThisMachine)
    } else if torchsnap_gadget_services::network::is_private(ip) {
        Some(PrivatePlace::LocalNetwork)
    } else {
        None
    }
}

/// How strongly a grant is highlighted. Spawning processes, talking to
/// any HTTP origin and opening arbitrary paths reach furthest outside
/// the sandbox; data the gadget only keeps for itself is informational.
pub fn severity(permission: &Permission) -> Severity {
    match permission {
        Permission::Command { .. } | Permission::OpenerOpenPath => Severity::Warning,
        // What the user copies in other apps can hold anything, passwords
        // among it.
        Permission::ClipboardWatch => Severity::Warning,
        Permission::HttpOrigin { origin } if origin == "*" => Severity::Warning,
        // An origin that names a private destination reaches a service
        // on this machine or the local network, past what other origins
        // may reach.
        Permission::HttpOrigin { origin } if private_place(origin).is_some() => Severity::Warning,
        // Whoever controls the name's DNS can point it at any device on
        // the local network.
        Permission::HttpLocalNetwork { .. } => Severity::Warning,
        Permission::HttpOrigin { .. }
        | Permission::OpenerScheme { .. }
        | Permission::OpenerRevealPath
        | Permission::FilesystemRead { .. }
        | Permission::FilesystemPick
        | Permission::Clipboard
        | Permission::WebsiteMetadata
        // It draws above the results without the user naming the gadget.
        | Permission::InlineView
        | Permission::AppCommand(_)
        | Permission::SystemAction(_)
        | Permission::DarkMode
        | Permission::Launchables(_) => Severity::Notice,
        Permission::SqlStorage { .. }
        | Permission::AppIcons
        | Permission::PathResolver => Severity::Info,
    }
}

fn item(permission: Permission, change: Change) -> PermissionItem {
    PermissionItem {
        severity: severity(&permission),
        permission,
        change,
    }
}

/// The incoming gadget's permissions, marked against `previous` when
/// it replaces another version, and the permissions `previous` had
/// that the incoming version drops. Without `previous` every item is
/// `Added`.
pub fn permission_items(
    incoming: &Manifest,
    previous: Option<&Manifest>,
) -> (Vec<PermissionItem>, Vec<PermissionItem>) {
    let incoming_permissions = permissions_of(incoming);
    let previous_permissions = previous.map(permissions_of).unwrap_or_default();

    let items = incoming_permissions
        .iter()
        .map(|permission| {
            let change = if previous_permissions
                .iter()
                .any(|previous| covers(previous, permission))
            {
                Change::Unchanged
            } else {
                Change::Added
            };
            item(permission.clone(), change)
        })
        .collect();
    let removed = previous_permissions
        .into_iter()
        .filter(|permission| {
            !incoming_permissions
                .iter()
                .any(|incoming| same_grant(permission, incoming))
        })
        .map(|permission| item(permission, Change::Removed))
        .collect();

    (items, removed)
}

/// Whether the installed grant `previous` already allows `incoming`, so
/// the update asks for nothing new: an equal grant, a database bound at
/// least as large, or the same command rule with no limit raised.
fn covers(previous: &Permission, incoming: &Permission) -> bool {
    match (previous, incoming) {
        (
            Permission::SqlStorage {
                max_bytes: installed,
            },
            Permission::SqlStorage { max_bytes: asked },
        ) => asked <= installed,
        (
            Permission::Command {
                limits: installed, ..
            },
            Permission::Command { limits: asked, .. },
        ) => same_command_rule(previous, incoming) && asked.within(installed),
        _ => previous == incoming,
    }
}

/// Whether two command rules run the same program with the same
/// arguments, folder and variables, whatever their limits.
fn same_command_rule(previous: &Permission, incoming: &Permission) -> bool {
    match (previous, incoming) {
        (
            Permission::Command {
                binary,
                argv,
                cwd,
                env,
                ..
            },
            Permission::Command {
                binary: other_binary,
                argv: other_argv,
                cwd: other_cwd,
                env: other_env,
                ..
            },
        ) => binary == other_binary && argv == other_argv && cwd == other_cwd && env == other_env,
        _ => false,
    }
}

/// Whether `previous` and `incoming` are the same grant, a database of any
/// bound being one and a command rule of any limits.
fn same_grant(previous: &Permission, incoming: &Permission) -> bool {
    matches!(
        (previous, incoming),
        (Permission::SqlStorage { .. }, Permission::SqlStorage { .. })
    ) || same_command_rule(previous, incoming)
        || previous == incoming
}

/// The grants of one manifest's `[permissions]` table as items for the
/// gadget cards, every one `Unchanged`, with `database_bytes` the bound of
/// its SQL database ([`database_bytes`]). A gadget that declares nothing
/// has no items.
pub fn declared_permission_items(
    declared: Option<&PermissionsDef>,
    database_bytes: Option<u64>,
) -> Vec<PermissionItem> {
    declared_permissions(declared, database_bytes)
        .into_iter()
        .map(|permission| item(permission, Change::Unchanged))
        .collect()
}

// =========================================================
// The review
// =========================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GadgetSummary {
    pub id: GadgetId,
    pub name: String,
    pub description: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewAction {
    Install,
    Replace {
        previous_version: String,
        relation: VersionRelation,
    },
    /// `reason` is a sentence for the user; `detail`, when present, is
    /// the technical error behind it, shown apart from the sentence.
    Reject {
        reason: String,
        detail: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReview {
    pub gadget: GadgetSummary,
    pub source_path: String,
    pub provenance: Option<Provenance>,
    pub action: ReviewAction,
    pub permissions: Vec<PermissionItem>,
    pub removed_permissions: Vec<PermissionItem>,
}

pub fn build_review(
    incoming: &Manifest,
    source_path: &Path,
    provenance: Option<Provenance>,
    decision: &InstallDecision,
) -> InstallReview {
    let (action, previous) = match decision {
        InstallDecision::Fresh => (ReviewAction::Install, None),
        InstallDecision::Replace { previous, relation } => (
            ReviewAction::Replace {
                previous_version: previous.gadget.version.clone(),
                relation: *relation,
            },
            Some(previous.as_ref()),
        ),
        InstallDecision::Reject { reason, detail } => (
            ReviewAction::Reject {
                reason: reason.clone(),
                detail: detail.clone(),
            },
            None,
        ),
    };
    let (permissions, removed_permissions) = permission_items(incoming, previous);

    InstallReview {
        gadget: GadgetSummary {
            id: incoming.gadget.id.clone(),
            name: incoming.gadget.name.clone(),
            description: incoming.gadget.description.clone(),
            version: incoming.gadget.version.clone(),
        },
        source_path: source_path.display().to_string(),
        provenance,
        action,
        permissions,
        removed_permissions,
    }
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
