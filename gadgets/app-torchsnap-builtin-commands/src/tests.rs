// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::testing::{self, AppCommandCall, Fakes};

fn started() -> testing::TestGadget<CommandsGadget> {
    testing::start::<CommandsGadget>().expect("the gadget starts")
}

/// What the launcher shows of one entry, and what it runs.
type Row<'a> = (
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a Icon>,
    Vec<String>,
    Option<Action<Command>>,
);

#[test]
fn the_catalog_holds_the_four_commands_in_their_order() {
    let gadget = started();
    let entries = testing::catalog(&gadget);
    let rows: Vec<Row<'_>> = entries
        .iter()
        .map(|entry| {
            (
                entry.key(),
                entry.title_text(),
                entry.subtitle_text(),
                entry.icon_ref(),
                entry
                    .keyword_list()
                    .iter()
                    .map(|keyword| keyword.as_str().to_owned())
                    .collect(),
                entry.actions().primary.clone(),
            )
        })
        .collect();

    let icon = |name: &str| Icon::Hero(name.to_owned());
    let icons = [
        icon("x-circle"),
        icon("cog-6-tooth"),
        icon("arrow-path"),
        icon("wrench-screwdriver"),
    ];
    let words = |list: &[&str]| list.iter().map(|&word| word.to_owned()).collect();
    let expected: Vec<Row<'_>> = vec![
        (
            "quit",
            "Quit Torchsnap",
            Some("Exit the application"),
            Some(&icons[0]),
            words(&["exit", "close"]),
            Some(Action::labeled("Quit", Command::Quit)),
        ),
        (
            "settings",
            "Settings",
            Some("Open Torchsnap preferences"),
            Some(&icons[1]),
            words(&["preferences", "config", "options"]),
            Some(Action::labeled("Open", Command::OpenSettings)),
        ),
        (
            "check-for-updates",
            "Check for Updates",
            Some("Look for a new version of Torchsnap"),
            Some(&icons[2]),
            words(&["update", "upgrade", "new version"]),
            Some(Action::labeled("Check", Command::CheckForUpdates)),
        ),
        (
            "devtools",
            "Developer Tools",
            Some("Open Torchsnap developer tools"),
            Some(&icons[3]),
            words(&["debug", "console", "logs", "dev"]),
            Some(Action::labeled("Open", Command::OpenDeveloperTools)),
        ),
    ];
    assert_eq!(rows, expected);
}

#[test]
fn each_entry_runs_its_command_and_dismisses() {
    let mut gadget = started();
    let cases = [
        (Command::Quit, AppCommandCall::Quit),
        (Command::OpenSettings, AppCommandCall::OpenSettings),
        (Command::CheckForUpdates, AppCommandCall::CheckForUpdates),
        (
            Command::OpenDeveloperTools,
            AppCommandCall::OpenDeveloperTools,
        ),
    ];
    for (command, call) in cases {
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(command));
        assert_eq!(cmd.effects(), [Effect::Dismiss], "{command:?}");
        assert_eq!(
            Fakes::current().app_commands().last(),
            Some(&call),
            "{command:?}"
        );
    }
    assert_eq!(Fakes::current().app_commands().len(), cases.len());
}

#[test]
fn a_command_that_fails_says_why_and_keeps_the_launcher() {
    let mut gadget = started();
    Fakes::current().fail_app_commands(true);
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Quit));
    assert_eq!(
        cmd.effects(),
        [Effect::Fail(
            "Could not run the command: the test switched the app commands to fail".to_owned()
        )]
    );
}
