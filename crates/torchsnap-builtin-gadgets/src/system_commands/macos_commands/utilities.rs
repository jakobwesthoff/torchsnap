// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Utility Commands (macOS)
//
// Empty trash, start screen saver, and eject disc.
// =========================================================

use std::process::Command;
use torchsnap_ui_kit::{Icon, Slot};

use crate::system_commands::{RunCommand, SystemCommand, run_on_enter};
use std::sync::Arc;
use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, NativeOutcome};

use crate::platform::scripts::ScriptRunner;

use super::run_tool;

// =========================================================
// Empty Trash
// =========================================================

pub struct EmptyTrash(pub Arc<dyn ScriptRunner>);

impl SystemCommand for EmptyTrash {
    fn id(&self) -> &str {
        "empty-trash"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Empty Trash".into(),
            subtitle: Some("Permanently delete all items in the Trash".into()),
            icon: Some(Icon::HeroIcon("trash".into())),
            keywords: vec![
                "trash".into(),
                "empty".into(),
                "bin".into(),
                "delete".into(),
            ],
            actions: run_on_enter(self.id(), "Empty").destructive(Slot::Primary),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        self.0
            .run_script(r#"tell application "Finder" to empty trash"#)?;
        Ok(NativeOutcome::dismiss())
    }
}

// =========================================================
// Start Screen Saver
// =========================================================

pub struct StartScreenSaver;

impl SystemCommand for StartScreenSaver {
    fn id(&self) -> &str {
        "start-screen-saver"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Start Screen Saver".into(),
            subtitle: Some("Activate the screen saver".into()),
            icon: Some(Icon::HeroIcon("tv".into())),
            keywords: vec!["screensaver".into(), "screen saver".into()],
            actions: run_on_enter(self.id(), "Start"),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        run_tool(
            Command::new("open").args(["-a", "ScreenSaverEngine"]),
            "start screen saver",
        )?;

        Ok(NativeOutcome::dismiss())
    }
}

// =========================================================
// Eject Disc
// =========================================================

pub struct EjectDisc;

impl SystemCommand for EjectDisc {
    fn id(&self) -> &str {
        "eject-disc"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Eject Disc".into(),
            subtitle: Some("Eject the optical disc".into()),
            icon: Some(Icon::HeroIcon("arrow-up-on-square".into())),
            keywords: vec![
                "eject".into(),
                "disc".into(),
                "disk".into(),
                "optical".into(),
            ],
            actions: run_on_enter(self.id(), "Eject"),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        run_tool(Command::new("drutil").arg("eject"), "eject disc via drutil")?;

        Ok(NativeOutcome::dismiss())
    }
}
