// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System Commands Gadget
//
// Provides platform-specific system commands (lock screen,
// sleep, restart, shutdown, appearance toggle, etc.) as
// launcher entries. Each command is a self-contained unit
// implementing the `SystemCommand` trait, assembled by a
// platform-specific factory function.
// =========================================================

/// The name no WASM gadget may take: the host's own system commands.
pub const LABEL: &str = "System Commands";

use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::caps::{CapRequest, ProvisionedCaps};

use crate::platform::scripts::ScriptRunner;
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogEntry, EntryActions, NativeOutcome,
};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, Search};

// =========================================================
// SystemCommand Trait
//
// Each system command declares its own identity, availability,
// catalog entry (title, icon, keywords), and execution logic.
// The gadget simply collects and delegates to these.
// =========================================================

pub(crate) trait SystemCommand: Send + Sync {
    /// Unique identifier within the gadget (e.g., "sleep", "lock-screen").
    fn id(&self) -> &str;

    /// Whether this command should appear in the launcher right now.
    /// Called on every search keystroke — implementations should be
    /// cheap (no I/O, or cached I/O).
    fn is_available(&self) -> bool;

    /// The catalog entry for this command (title, subtitle, icon,
    /// keywords, and actions built with [`run_on_enter`]).
    fn entry(&self) -> CatalogEntry<RunCommand>;

    /// Execute the command and return the post-action (dismiss, keep open, etc.).
    fn execute(&self) -> anyhow::Result<NativeOutcome>;
}

// =========================================================
// Platform-Specific Command Factories
//
// On macOS, the `macos_commands` module provides the full
// set of system commands. On other platforms, the factory
// returns an empty list — no commands, no entries.
// =========================================================

/// The id of the gadget, built once from a literal that follows the id rule.
static ID: LazyLock<GadgetId> =
    LazyLock::new(|| GadgetId::new("system-commands").expect("a literal that follows the id rule"));

/// The id the host registers the gadget under.
pub fn gadget_id() -> &'static GadgetId {
    &ID
}

#[cfg(target_os = "macos")]
mod macos_commands;

#[cfg(target_os = "macos")]
use macos_commands::system_commands;

#[cfg(not(target_os = "macos"))]
fn system_commands(_scripts: Arc<dyn ScriptRunner>) -> Vec<Box<dyn SystemCommand>> {
    vec![]
}

// =========================================================
// SystemCommandsGadget
// =========================================================

pub struct SystemCommandsGadget {
    #[allow(dead_code)]
    caps: Arc<ProvisionedCaps>,
    commands: Vec<Box<dyn SystemCommand>>,
}

impl SystemCommandsGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, scripts: Arc<dyn ScriptRunner>) -> Self {
        Self {
            caps,
            commands: system_commands(scripts),
        }
    }
}

/// What a system command entry does: run the command with this id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCommand(pub String);

/// The actions of a system command entry: Enter runs it.
//
// TODO: REMOVE the `expect` below as soon as Linux has system
// commands (todo `01M5Q6BWVG919KRWNQXR2T033N-add-system-commands-on-linux.md`).
// The non-macOS `system_commands()` returns no commands yet, so this
// shared helper has no caller there and the Linux build reports it as
// dead code. It is an `expect`, not an `allow`: the first Linux
// command that calls it turns the expectation into an
// "unfulfilled lint expectation" error, so it cannot outlive the gap.
// Test builds call it from the unit tests, hence `not(test)`.
#[cfg_attr(
    not(any(target_os = "macos", test)),
    expect(
        dead_code,
        reason = "no system commands on this platform yet; see the TODO above"
    )
)]
pub(crate) fn run_on_enter(id: &str, label: &str) -> EntryActions<RunCommand> {
    EntryActions::new().primary(label, RunCommand(id.to_string()))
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
        self.commands
            .iter()
            .filter(|cmd| cmd.is_available())
            .map(|cmd| cmd.entry())
            .collect()
    }

    fn execute(&self, RunCommand(id): RunCommand) -> anyhow::Result<NativeOutcome> {
        let cmd = self
            .commands
            .iter()
            .find(|cmd| cmd.id() == id)
            .ok_or_else(|| anyhow::anyhow!("unknown system command: {id}"))?;

        cmd.execute()
    }
}

#[cfg(test)]
mod tests;
