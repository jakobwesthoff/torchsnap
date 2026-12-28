// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::host::testing::RecordingHost;

type Run = fn(&AppCommandsCap) -> Result<(), AppCommandsCapError>;

/// Each command with its method and the call it makes on the host.
const COMMANDS: [(AppCommand, Run, &str); 4] = [
    (AppCommand::Quit, AppCommandsCap::quit, "quit"),
    (
        AppCommand::OpenSettings,
        AppCommandsCap::open_settings,
        "show_settings None",
    ),
    (
        AppCommand::CheckForUpdates,
        AppCommandsCap::check_for_updates,
        "check_for_updates",
    ),
    (
        AppCommand::OpenDeveloperTools,
        AppCommandsCap::open_developer_tools,
        "show_devtools",
    ),
];

#[test]
fn a_command_runs_with_its_own_grant() {
    for (command, run, call) in COMMANDS {
        let host = Arc::new(RecordingHost::default());
        let cap = AppCommandsCap::new(host.clone(), BTreeSet::from([command]));

        run(&cap).expect("granted");

        assert_eq!(host.calls(), [call]);
    }
}

#[test]
fn a_command_is_refused_when_only_the_others_are_granted() {
    for (command, run, _) in COMMANDS {
        let host = Arc::new(RecordingHost::default());
        let others = COMMANDS
            .iter()
            .map(|(other, _, _)| *other)
            .filter(|other| *other != command)
            .collect();
        let cap = AppCommandsCap::new(host.clone(), others);

        let error = run(&cap).expect_err("not granted");

        assert_eq!(
            error.guest_message(),
            format!("{} not granted", command.name())
        );
        assert!(host.calls().is_empty(), "{:?}", host.calls());
    }
}
