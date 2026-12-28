// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Built-in Commands Gadget
//
// Provides always-available app commands: Quit, Settings,
// Check for Updates, and Developer Tools.
// These appear in the launcher's result list alongside results
// from other gadgets.
// =========================================================

use std::sync::LazyLock;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Actions;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_manifest::GadgetId;

use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, NativeOutcome};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, Search};

/// The name no WASM gadget may take: the host's own commands (Quit,
/// Settings, Check for Updates, Developer Tools).
pub const LABEL: &str = "Commands";

/// The id of the gadget, built once from a literal that follows the id rule.
static ID: LazyLock<GadgetId> = LazyLock::new(|| {
    GadgetId::new("app-torchsnap-builtin-commands").expect("a literal that follows the id rule")
});

pub struct BuiltInCommandsGadget;

/// The id the host registers the gadget under.
pub fn gadget_id() -> &'static GadgetId {
    &ID
}

impl Gadget for BuiltInCommandsGadget {
    fn id(&self) -> &GadgetId {
        &ID
    }

    // `disable()` is the default no-op, so quit does not wait for `enable()`.
    // A gadget that gains a `disable()` must drop this override.
    fn has_disable(&self) -> bool {
        false
    }
}

/// What each built-in entry does. Each maps to a host-level
/// post-action the host carries out itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Quit,
    ShowSettings,
    CheckForUpdates,
    ShowDevtools,
}

impl Search for BuiltInCommandsGadget {
    type Command = Command;

    fn entries(&self) -> Vec<CatalogEntry<Command>> {
        vec![
            CatalogEntry {
                id: "quit".into(),
                title: "Quit Torchsnap".into(),
                subtitle: Some("Exit the application".into()),
                icon: Some(EntryIcon::Hero("x-circle".into())),
                keywords: vec!["exit".into(), "close".into()],
                actions: Actions::new().primary("Quit", Command::Quit),
            },
            CatalogEntry {
                id: "settings".into(),
                title: "Settings".into(),
                subtitle: Some("Open Torchsnap preferences".into()),
                icon: Some(EntryIcon::Hero("cog-6-tooth".into())),
                keywords: vec!["preferences".into(), "config".into(), "options".into()],
                actions: Actions::new().primary("Open", Command::ShowSettings),
            },
            CatalogEntry {
                id: "check-for-updates".into(),
                title: "Check for Updates".into(),
                subtitle: Some("Look for a new version of Torchsnap".into()),
                icon: Some(EntryIcon::Hero("arrow-path".into())),
                keywords: vec!["update".into(), "upgrade".into(), "new version".into()],
                actions: Actions::new().primary("Check", Command::CheckForUpdates),
            },
            CatalogEntry {
                id: "devtools".into(),
                title: "Developer Tools".into(),
                subtitle: Some("Open Torchsnap developer tools".into()),
                icon: Some(EntryIcon::Hero("wrench-screwdriver".into())),
                keywords: vec![
                    "debug".into(),
                    "console".into(),
                    "logs".into(),
                    "dev".into(),
                ],
                actions: Actions::new().primary("Open", Command::ShowDevtools),
            },
        ]
    }

    fn execute(
        &self,
        command: Command,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        Ok(match command {
            Command::Quit => NativeOutcome::quit(),
            Command::ShowSettings => NativeOutcome::show_settings(),
            Command::CheckForUpdates => NativeOutcome::check_for_updates(),
            Command::ShowDevtools => NativeOutcome::show_devtools(),
        })
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
