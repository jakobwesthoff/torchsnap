// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The commands of the computer as entries of the launcher: lock the
//! screen, sleep, restart, shut down, log out, dark mode, the trash, the
//! screen saver and the disc.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::system_actions::SystemAction;

struct SystemCommandsGadget {
    /// What the computer offered when the gadget started.
    available: Vec<SystemAction>,
}

define_gadget!(SystemCommandsGadget);

/// What the launcher shows of one action.
struct Entry {
    action: SystemAction,
    /// The launcher's history counts uses by this id, so it never changes.
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    /// A Hero icon.
    icon: &'static str,
    keywords: &'static [&'static str],
    /// The label of the Enter action.
    label: &'static str,
    /// Cannot be taken back, so the launcher asks first when the user
    /// turned that on.
    destructive: bool,
}

/// The entries in the order the launcher lists them.
const ENTRIES: [Entry; 9] = [
    Entry {
        action: SystemAction::LockScreen,
        id: "lock-screen",
        title: "Lock Screen",
        subtitle: "Lock this computer",
        icon: "lock-closed",
        keywords: &["lock", "screen", "security"],
        label: "Lock",
        destructive: false,
    },
    Entry {
        action: SystemAction::Sleep,
        id: "sleep",
        title: "Sleep",
        subtitle: "Put this computer to sleep",
        icon: "moon",
        keywords: &["sleep", "suspend"],
        label: "Sleep",
        destructive: false,
    },
    Entry {
        action: SystemAction::Restart,
        id: "restart",
        title: "Restart",
        subtitle: "Restart this computer",
        icon: "arrow-path",
        keywords: &["restart", "reboot"],
        label: "Restart",
        destructive: true,
    },
    Entry {
        action: SystemAction::ShutDown,
        id: "shutdown",
        title: "Shut Down",
        subtitle: "Shut down this computer",
        icon: "power",
        keywords: &["shutdown", "power off", "turn off"],
        label: "Shut Down",
        destructive: true,
    },
    Entry {
        action: SystemAction::LogOut,
        id: "log-out",
        title: "Log Out",
        subtitle: "Log out of this user account",
        icon: "arrow-right-on-rectangle",
        keywords: &["log out", "logout", "sign out"],
        label: "Log Out",
        destructive: true,
    },
    Entry {
        action: SystemAction::ToggleDarkMode,
        id: "toggle-appearance",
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
        destructive: false,
    },
    Entry {
        action: SystemAction::EmptyTrash,
        id: "empty-trash",
        title: "Empty Trash",
        subtitle: "Permanently delete all items in the Trash",
        icon: "trash",
        keywords: &["trash", "empty", "bin", "delete"],
        label: "Empty",
        destructive: true,
    },
    Entry {
        action: SystemAction::StartScreenSaver,
        id: "start-screen-saver",
        title: "Start Screen Saver",
        subtitle: "Activate the screen saver",
        icon: "tv",
        keywords: &["screensaver", "screen saver"],
        label: "Start",
        destructive: false,
    },
    Entry {
        action: SystemAction::EjectDisc,
        id: "eject-disc",
        title: "Eject Disc",
        subtitle: "Eject the optical disc",
        icon: "arrow-up-on-square",
        keywords: &["eject", "disc", "disk", "optical"],
        label: "Eject",
        destructive: false,
    },
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Msg {
    /// The user ran the entry of the action.
    Run(SystemAction),
    /// The system took the action on, or `failure` says why not.
    Ended {
        action: SystemAction,
        failure: Option<String>,
    },
}

impl Entry {
    fn item(&self) -> ui::Item<Msg> {
        let mut actions = Actions::new().primary(self.label, Msg::Run(self.action));
        if self.destructive {
            actions.primary = actions.primary.map(Action::destructive);
        }
        ui::item(self.id, self.title)
            .subtitle(self.subtitle)
            .icon(Icon::Hero(self.icon.into()))
            .keywords(self.keywords.iter().copied())
            .with_actions(actions)
    }
}

fn entry_of(action: SystemAction) -> &'static Entry {
    ENTRIES
        .iter()
        .find(|entry| entry.action == action)
        .expect("every action has an entry")
}

impl Gadget for SystemCommandsGadget {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let available = system_actions::available();
        Ok((Self { available }, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        let GadgetEvent::Msg(message) = event else {
            return Cmd::none();
        };
        match message {
            // The system may wait for the user's consent for longer than a
            // call of the gadget may run, so a task waits. The launcher
            // stays open until the task ends.
            Msg::Run(action) => Cmd::task(action.name(), async move {
                let failure = system_actions::run(action).await.err();
                Msg::Ended {
                    action,
                    failure: failure.map(|error| error.to_string()),
                }
            }),
            Msg::Ended { failure: None, .. } => Cmd::dismiss(),
            Msg::Ended {
                action,
                failure: Some(why),
            } => Cmd::show_message(format!("{} failed: {why}", entry_of(action).title)),
        }
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        ENTRIES
            .iter()
            .filter(|entry| self.available.contains(&entry.action))
            .map(Entry::item)
            .collect()
    }
}

#[cfg(test)]
mod tests;
