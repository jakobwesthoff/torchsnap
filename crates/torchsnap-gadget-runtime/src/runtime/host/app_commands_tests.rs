// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bindings::torchsnap::host::app_commands::{AppCommandError as Wit, Host};

use super::super::test_support::{
    OP, assert_needs_a_recent_user_action, edit_caps, failures, stamp_aged, state_with_console,
};
use super::*;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::permissions::AppCommand;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

type Call = fn(&mut GadgetState) -> Result<(), Wit>;

/// Each import with its command and the call it makes on the host.
const IMPORTS: [(AppCommand, Call, &str); 4] = [
    (AppCommand::Quit, <GadgetState as Host>::quit, "quit"),
    (
        AppCommand::OpenSettings,
        <GadgetState as Host>::open_settings,
        "show_settings None",
    ),
    (
        AppCommand::CheckForUpdates,
        <GadgetState as Host>::check_for_updates,
        "check_for_updates",
    ),
    (
        AppCommand::OpenDeveloperTools,
        <GadgetState as Host>::open_developer_tools,
        "show_devtools",
    ),
];

fn state_with_commands(
    collector: &Collector,
    host: &Arc<RecordingHost>,
    granted: BTreeSet<AppCommand>,
) -> GadgetState {
    let mut state = state_with_console(collector);
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
    edit_caps(&mut state, |caps| {
        caps.app_commands = Some(Arc::new(AppCommandsCap::new(host.clone(), granted)));
    });
    state
}

#[test]
fn each_command_runs_for_a_recent_user_action_only() {
    for (command, import, call) in IMPORTS {
        let host = Arc::new(RecordingHost::default());
        let state = state_with_commands(&Collector::new(true), &host, BTreeSet::from([command]));

        assert_needs_a_recent_user_action(
            state,
            |state| matches!(import(state), Err(Wit::Denied(why)) if why == "needs a user action"),
        );

        // The two recent ages of the helper reach the host.
        assert_eq!(host.calls(), [call, call]);
    }
}

#[test]
fn a_command_without_its_grant_is_denied_and_recorded() {
    let collector = Collector::new(true);
    let host = Arc::new(RecordingHost::default());
    let mut state = state_with_commands(&collector, &host, BTreeSet::from([AppCommand::Quit]));

    let error = state.open_settings().expect_err("only `quit` is granted");

    assert!(
        matches!(&error, Wit::Denied(why) if why == "open-settings not granted"),
        "{error:?}"
    );
    assert!(host.calls().is_empty());
    let records = failures(&collector, "gadget.cap.app-commands");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "Could not complete app-commands open_settings: permission denied: open-settings not granted"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}
