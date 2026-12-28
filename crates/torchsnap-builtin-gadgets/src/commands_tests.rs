// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn each_entry_runs_its_own_command() {
    let commands: Vec<(String, Command)> = Search::entries(&BuiltInCommandsGadget)
        .into_iter()
        .map(|entry| {
            let command = entry.actions.primary.expect("primary action").command;
            (String::from(entry.id), command)
        })
        .collect();
    assert_eq!(
        commands,
        [
            ("quit".to_string(), Command::Quit),
            ("settings".to_string(), Command::ShowSettings),
            ("check-for-updates".to_string(), Command::CheckForUpdates),
            ("devtools".to_string(), Command::ShowDevtools),
        ]
    );
}

#[test]
fn commands_map_to_host_outcomes() {
    let gadget = BuiltInCommandsGadget;
    assert_eq!(
        Search::execute(&gadget, Command::Quit, None).expect("runs"),
        NativeOutcome::quit()
    );
    assert_eq!(
        Search::execute(&gadget, Command::ShowSettings, None).expect("runs"),
        NativeOutcome::show_settings()
    );
    assert_eq!(
        Search::execute(&gadget, Command::CheckForUpdates, None).expect("runs"),
        NativeOutcome::check_for_updates()
    );
    assert_eq!(
        Search::execute(&gadget, Command::ShowDevtools, None).expect("runs"),
        NativeOutcome::show_devtools()
    );
}
