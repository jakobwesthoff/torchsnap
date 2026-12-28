// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::testing::AppCommandCall;
use crate::torchsnap::host::app_commands::AppCommandError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (Wit::Denied("a".into()), AppCommandError::Denied("a".into())),
        (Wit::Other("b".into()), AppCommandError::Other("b".into())),
    ];
    for (wit, expected) in cases {
        assert_eq!(AppCommandError::from(wit), expected);
    }
}

#[test]
fn the_error_names_its_case() {
    assert_eq!(
        AppCommandError::Denied("quit not granted".into()).to_string(),
        "not permitted: quit not granted"
    );
    assert_eq!(AppCommandError::Other("gone".into()).to_string(), "gone");
}

#[test]
fn each_call_reaches_the_fakes_as_its_own_command() {
    let fakes = crate::testing::fakes();
    quit().expect("runs");
    open_settings().expect("runs");
    check_for_updates().expect("runs");
    open_developer_tools().expect("runs");
    assert_eq!(
        fakes.app_commands(),
        [
            AppCommandCall::Quit,
            AppCommandCall::OpenSettings,
            AppCommandCall::CheckForUpdates,
            AppCommandCall::OpenDeveloperTools,
        ]
    );
    fakes.fail_app_commands(true);
    assert!(matches!(quit(), Err(AppCommandError::Other(_))));
    assert_eq!(fakes.app_commands().len(), 4);
}
