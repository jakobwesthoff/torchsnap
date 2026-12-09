// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Power & Session Commands (macOS)
//
// Lock screen, sleep, restart, shutdown, and log out.
// =========================================================

use std::process::Command;
use torchsnap_ui_kit::{Icon, Slot};

use crate::system_commands::{RunCommand, SystemCommand, run_on_enter};
use std::sync::Arc;
use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, NativeOutcome};

use crate::platform::scripts::ScriptRunner;

use super::run_tool;

// =========================================================
// Lock Screen
// =========================================================

pub struct LockScreen;

impl SystemCommand for LockScreen {
    fn id(&self) -> &str {
        "lock-screen"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Lock Screen".into(),
            subtitle: Some("Lock this Mac".into()),
            icon: Some(Icon::HeroIcon("lock-closed".into())),
            keywords: vec!["lock".into(), "screen".into(), "security".into()],
            actions: run_on_enter(self.id(), "Lock"),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        // `pmset displaysleepnow` puts the display to sleep, which
        // triggers the lock screen if "require password" is enabled
        // in System Settings (the default on modern macOS).
        run_tool(
            Command::new("pmset").arg("displaysleepnow"),
            "lock screen via pmset",
        )?;

        Ok(NativeOutcome::dismiss())
    }
}

// =========================================================
// Sleep
// =========================================================

pub struct Sleep(pub Arc<dyn ScriptRunner>);

impl SystemCommand for Sleep {
    fn id(&self) -> &str {
        "sleep"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Sleep".into(),
            subtitle: Some("Put this Mac to sleep".into()),
            icon: Some(Icon::HeroIcon("moon".into())),
            keywords: vec!["sleep".into(), "suspend".into()],
            actions: run_on_enter(self.id(), "Sleep"),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        self.0
            .run_script(r#"tell application "System Events" to sleep"#)?;
        Ok(NativeOutcome::dismiss())
    }
}

// =========================================================
// Restart
// =========================================================

pub struct Restart(pub Arc<dyn ScriptRunner>);

impl SystemCommand for Restart {
    fn id(&self) -> &str {
        "restart"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Restart".into(),
            subtitle: Some("Restart this Mac".into()),
            icon: Some(Icon::HeroIcon("arrow-path".into())),
            keywords: vec!["restart".into(), "reboot".into()],
            actions: run_on_enter(self.id(), "Restart").destructive(Slot::Primary),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        self.0
            .run_script(r#"tell application "System Events" to restart"#)?;
        Ok(NativeOutcome::dismiss())
    }
}

// =========================================================
// Shutdown
// =========================================================

pub struct Shutdown(pub Arc<dyn ScriptRunner>);

impl SystemCommand for Shutdown {
    fn id(&self) -> &str {
        "shutdown"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Shut Down".into(),
            subtitle: Some("Shut down this Mac".into()),
            icon: Some(Icon::HeroIcon("power".into())),
            keywords: vec!["shutdown".into(), "power off".into(), "turn off".into()],
            actions: run_on_enter(self.id(), "Shut Down").destructive(Slot::Primary),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        self.0
            .run_script(r#"tell application "System Events" to shut down"#)?;
        Ok(NativeOutcome::dismiss())
    }
}

// =========================================================
// Log Out
// =========================================================

pub struct LogOut(pub Arc<dyn ScriptRunner>);

impl SystemCommand for LogOut {
    fn id(&self) -> &str {
        "log-out"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Log Out".into(),
            subtitle: Some("Log out of this user account".into()),
            icon: Some(Icon::HeroIcon("arrow-right-on-rectangle".into())),
            keywords: vec!["log out".into(), "logout".into(), "sign out".into()],
            actions: run_on_enter(self.id(), "Log Out").destructive(Slot::Primary),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        self.0
            .run_script(r#"tell application "System Events" to log out"#)?;
        Ok(NativeOutcome::dismiss())
    }
}
