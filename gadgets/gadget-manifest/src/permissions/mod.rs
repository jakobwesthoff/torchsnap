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
// 0021 for the full trust-model rationale.
// =========================================================

use std::collections::BTreeSet;

use serde::Deserialize;

use super::error::PermissionError;

mod app_commands;
mod launchables;
pub use app_commands::AppCommand;

mod system_actions;
pub use launchables::LaunchableKind;
pub use system_actions::SystemAction;

pub(super) mod opener;
pub use opener::OpenerPermissionsDef;

pub(super) mod http;
pub use http::HttpPermissionsDef;

pub(super) mod filesystem;
pub use filesystem::FsPermissionsDef;

pub(super) mod command;
pub use command::{ArgvConstraint, CommandPermissionDef};
pub use command::{argv_glob, is_opener_name, path_tokens};

/// `[permissions]` block.
///
/// A key this table, its sub-tables or a command rule does not know
/// refuses the manifest: a misspelt grant would otherwise read as not
/// granted, and the gadget would meet the refusal far from the typo.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionsDef {
    /// `[permissions.opener]` — URL-opening + path-handling
    /// capabilities.
    pub opener: Option<OpenerPermissionsDef>,
    /// `[permissions.http]` — HTTP fetch capability.
    pub http: Option<HttpPermissionsDef>,
    /// `[permissions.filesystem]` — read-only filesystem access
    /// via the `filesystem.read` / `exists` / `metadata` host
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
    /// `permissions.clipboard` — opt-in for clipboard write.
    #[serde(default)]
    pub clipboard: bool,
    /// `permissions.clipboard-watch`: opt-in for hearing of every copy the
    /// user makes, in any app, through the `clipboard-watch` import.
    #[serde(default, rename = "clipboard-watch")]
    pub clipboard_watch: bool,
    /// `permissions.app-icons` — opt-in for the icons of installed apps.
    #[serde(default, rename = "app-icons")]
    pub app_icons: bool,
    /// `permissions.path-resolver` — opt-in for runtime path
    /// resolution via the `paths::resolve` WIT import.
    #[serde(default, rename = "path-resolver")]
    pub path_resolver: bool,
    /// `permissions.inline-view` — the gadget may answer a search with
    /// an inline view above the results, without the user naming it.
    #[serde(default, rename = "inline-view")]
    pub inline_view: bool,
    /// `permissions.app-commands` — the app's own commands the gadget
    /// may run through the `app-commands` import.
    #[serde(default, rename = "app-commands")]
    pub app_commands: BTreeSet<AppCommand>,
    /// `permissions.system-actions` — the actions of the computer the
    /// gadget may start through the `system-actions` import.
    #[serde(default, rename = "system-actions")]
    pub system_actions: BTreeSet<SystemAction>,
    /// `permissions.dark-mode` — opt-in for reading and setting the
    /// computer's dark mode through the `dark-mode` import.
    #[serde(default, rename = "dark-mode")]
    pub dark_mode: bool,
    /// `permissions.launchables` — the kinds of launchables the gadget may
    /// list and open through the `launchables` import.
    #[serde(default)]
    pub launchables: BTreeSet<LaunchableKind>,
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
        clipboard: permissions.clipboard,
        clipboard_watch: permissions.clipboard_watch,
        app_icons: permissions.app_icons,
        path_resolver: permissions.path_resolver,
        inline_view: permissions.inline_view,
        app_commands: permissions.app_commands,
        system_actions: permissions.system_actions,
        dark_mode: permissions.dark_mode,
        launchables: permissions.launchables,
    })
}

#[cfg(test)]
mod tests;
