// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's own commands as entries of the launcher: quit, the
//! settings, the update check and the developer tools.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::app_commands::AppCommandError;
use torchsnap_gadget_sdk::prelude::*;

struct CommandsGadget;

define_gadget!(CommandsGadget);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Command {
    Quit,
    OpenSettings,
    CheckForUpdates,
    OpenDeveloperTools,
}

impl Command {
    /// Ask the host to run the command.
    fn run(self) -> Result<(), AppCommandError> {
        match self {
            Self::Quit => app_commands::quit(),
            Self::OpenSettings => app_commands::open_settings(),
            Self::CheckForUpdates => app_commands::check_for_updates(),
            Self::OpenDeveloperTools => app_commands::open_developer_tools(),
        }
    }
}

impl Gadget for CommandsGadget {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        Ok((Self, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        let GadgetEvent::Msg(command) = event else {
            return Cmd::none();
        };
        match command.run() {
            Ok(()) => Cmd::dismiss(),
            Err(error) => Cmd::fail(format!("Could not run the command: {error}")),
        }
    }

    // The keys are what the host files frecency under, and the launcher
    // drops `devtools` in a build without the developer tools.
    fn catalog(&self) -> Vec<ui::Item<Command>> {
        vec![
            ui::item("quit", "Quit Torchsnap")
                .subtitle("Exit the application")
                .icon(Icon::Hero("x-circle".into()))
                .keywords(["exit", "close"])
                .primary("Quit", Command::Quit),
            ui::item("settings", "Settings")
                .subtitle("Open Torchsnap preferences")
                .icon(Icon::Hero("cog-6-tooth".into()))
                .keywords(["preferences", "config", "options"])
                .primary("Open", Command::OpenSettings),
            ui::item("check-for-updates", "Check for Updates")
                .subtitle("Look for a new version of Torchsnap")
                .icon(Icon::Hero("arrow-path".into()))
                .keywords(["update", "upgrade", "new version"])
                .primary("Check", Command::CheckForUpdates),
            ui::item("devtools", "Developer Tools")
                .subtitle("Open Torchsnap developer tools")
                .icon(Icon::Hero("wrench-screwdriver".into()))
                .keywords(["debug", "console", "logs", "dev"])
                .primary("Open", Command::OpenDeveloperTools),
        ]
    }
}

#[cfg(test)]
mod tests;
