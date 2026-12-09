// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Appearance Command (macOS)
//
// Toggle between dark and light mode. A single command that
// is always available — no need to query the current state,
// which avoids osascript roundtrips on every keystroke.
// =========================================================

use crate::system_commands::{RunCommand, SystemCommand, run_on_enter};
use std::sync::Arc;
use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, NativeOutcome};
use torchsnap_ui_kit::Icon;

use crate::platform::scripts::ScriptRunner;

// =========================================================
// Toggle Dark / Light Mode
// =========================================================

pub struct ToggleAppearance(pub Arc<dyn ScriptRunner>);

impl SystemCommand for ToggleAppearance {
    fn id(&self) -> &str {
        "toggle-appearance"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn entry(&self) -> CatalogEntry<RunCommand> {
        CatalogEntry {
            id: self.id().into(),
            title: "Toggle Dark / Light Mode".into(),
            subtitle: Some("Switch system appearance between dark and light".into()),
            icon: Some(Icon::HeroIcon("moon".into())),
            keywords: vec![
                "dark mode".into(),
                "dark".into(),
                "light mode".into(),
                "light".into(),
                "bright".into(),
                "night".into(),
                "appearance".into(),
            ],
            actions: run_on_enter(self.id(), "Toggle"),
        }
    }

    fn execute(&self) -> anyhow::Result<NativeOutcome> {
        self.0.run_script(
            r#"tell application "System Events" to tell appearance preferences to set dark mode to not dark mode"#,
        )?;
        Ok(NativeOutcome::dismiss())
    }
}
