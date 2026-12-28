// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System Commands Gadget
//
// Lists the actions of the system (lock screen, sleep, restart,
// shut down, dark mode and the others) as launcher entries. The
// `SystemActions` port says which ones this system has and runs
// them; the gadget gives each its entry.
// =========================================================

/// The name no WASM gadget may take: the host's own system commands.
pub const LABEL: &str = "System Commands";

use std::sync::{Arc, LazyLock};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::{Action, Actions};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::caps::{CapRequest, ProvisionedCaps};

use crate::ports::system_actions::{SystemAction, SystemActions};
use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, NativeOutcome};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, Search};

/// The id of the gadget, built once from a literal that follows the id rule.
static ID: LazyLock<GadgetId> = LazyLock::new(|| {
    GadgetId::new("app-torchsnap-system-commands").expect("a literal that follows the id rule")
});

/// The id the host registers the gadget under.
pub fn gadget_id() -> &'static GadgetId {
    &ID
}

// =========================================================
// The Entries
//
// Each action's id is the id of its launcher entry and of its
// `RunCommand`, and the launcher's history counts uses by it, so an
// id never changes.
// =========================================================

fn command_id(action: SystemAction) -> &'static str {
    match action {
        SystemAction::LockScreen => "lock-screen",
        SystemAction::Sleep => "sleep",
        SystemAction::Restart => "restart",
        SystemAction::ShutDown => "shutdown",
        SystemAction::LogOut => "log-out",
        SystemAction::ToggleDarkMode => "toggle-appearance",
        SystemAction::EmptyTrash => "empty-trash",
        SystemAction::StartScreenSaver => "start-screen-saver",
        SystemAction::EjectDisc => "eject-disc",
    }
}

/// The texts of an entry: title, subtitle, Hero icon, keywords and the
/// label of the Enter action.
struct EntryText {
    title: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    keywords: &'static [&'static str],
    label: &'static str,
}

// TODO: The subtitles name "this Mac". Word them for every system with
// the first Linux system action (todo
// `01M5Q6BWVG919KRWNQXR2T033N-add-system-commands-on-linux.md`).
fn entry_text(action: SystemAction) -> EntryText {
    match action {
        SystemAction::LockScreen => EntryText {
            title: "Lock Screen",
            subtitle: "Lock this Mac",
            icon: "lock-closed",
            keywords: &["lock", "screen", "security"],
            label: "Lock",
        },
        SystemAction::Sleep => EntryText {
            title: "Sleep",
            subtitle: "Put this Mac to sleep",
            icon: "moon",
            keywords: &["sleep", "suspend"],
            label: "Sleep",
        },
        SystemAction::Restart => EntryText {
            title: "Restart",
            subtitle: "Restart this Mac",
            icon: "arrow-path",
            keywords: &["restart", "reboot"],
            label: "Restart",
        },
        SystemAction::ShutDown => EntryText {
            title: "Shut Down",
            subtitle: "Shut down this Mac",
            icon: "power",
            keywords: &["shutdown", "power off", "turn off"],
            label: "Shut Down",
        },
        SystemAction::LogOut => EntryText {
            title: "Log Out",
            subtitle: "Log out of this user account",
            icon: "arrow-right-on-rectangle",
            keywords: &["log out", "logout", "sign out"],
            label: "Log Out",
        },
        SystemAction::ToggleDarkMode => EntryText {
            title: "Toggle Dark / Light Mode",
            subtitle: "Switch system appearance between dark and light",
            icon: "moon",
            keywords: &[
                "dark mode",
                "dark",
                "light mode",
                "light",
                "bright",
                "night",
                "appearance",
            ],
            label: "Toggle",
        },
        SystemAction::EmptyTrash => EntryText {
            title: "Empty Trash",
            subtitle: "Permanently delete all items in the Trash",
            icon: "trash",
            keywords: &["trash", "empty", "bin", "delete"],
            label: "Empty",
        },
        SystemAction::StartScreenSaver => EntryText {
            title: "Start Screen Saver",
            subtitle: "Activate the screen saver",
            icon: "tv",
            keywords: &["screensaver", "screen saver"],
            label: "Start",
        },
        SystemAction::EjectDisc => EntryText {
            title: "Eject Disc",
            subtitle: "Eject the optical disc",
            icon: "arrow-up-on-square",
            keywords: &["eject", "disc", "disk", "optical"],
            label: "Eject",
        },
    }
}

/// Restart, Shut Down, Log Out and Empty Trash cannot be taken back, so
/// the launcher asks first when the user turned that on.
fn is_destructive(action: SystemAction) -> bool {
    matches!(
        action,
        SystemAction::Restart
            | SystemAction::ShutDown
            | SystemAction::LogOut
            | SystemAction::EmptyTrash
    )
}

fn entry(action: SystemAction) -> CatalogEntry<RunCommand> {
    let id = command_id(action);
    let text = entry_text(action);
    let mut actions = run_on_enter(id, text.label);
    if is_destructive(action) {
        actions.primary = actions.primary.map(Action::destructive);
    }
    CatalogEntry {
        id: id.into(),
        title: text.title.into(),
        subtitle: Some(text.subtitle.into()),
        icon: Some(EntryIcon::Hero(text.icon.into())),
        keywords: text
            .keywords
            .iter()
            .map(|&keyword| keyword.into())
            .collect(),
        actions,
    }
}

// =========================================================
// SystemCommandsGadget
// =========================================================

pub struct SystemCommandsGadget {
    #[allow(dead_code)]
    caps: Arc<ProvisionedCaps>,
    actions: Arc<dyn SystemActions>,
    /// What `actions` had when the gadget was built, in list order.
    available: Vec<SystemAction>,
}

impl SystemCommandsGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, actions: Arc<dyn SystemActions>) -> Self {
        let available = actions.available();
        Self {
            caps,
            actions,
            available,
        }
    }
}

/// What a system command entry does: run the command with this id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCommand(pub String);

/// The actions of a system command entry: Enter runs it.
pub(crate) fn run_on_enter(id: &str, label: &str) -> Actions<RunCommand> {
    Actions::new().primary(label, RunCommand(id.to_string()))
}

impl Gadget for SystemCommandsGadget {
    fn id(&self) -> &GadgetId {
        &ID
    }

    // `disable()` is the default no-op, so quit does not wait for `enable()`.
    // A gadget that gains a `disable()` must drop this override.
    fn has_disable(&self) -> bool {
        false
    }
}

impl Search for SystemCommandsGadget {
    type Command = RunCommand;

    fn entries(&self) -> Vec<CatalogEntry<RunCommand>> {
        self.available.iter().copied().map(entry).collect()
    }

    fn execute(
        &self,
        RunCommand(id): RunCommand,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let action = self
            .available
            .iter()
            .copied()
            .find(|&action| command_id(action) == id)
            .ok_or_else(|| anyhow::anyhow!("unknown system command: {id}"))?;

        self.actions.run(action)?;
        Ok(NativeOutcome::dismiss())
    }
}

#[cfg(test)]
mod tests;
