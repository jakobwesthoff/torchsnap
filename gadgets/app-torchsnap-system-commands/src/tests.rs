// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::dark_mode::DarkModeError;
use torchsnap_gadget_sdk::system_actions::SystemActionError;
use torchsnap_gadget_sdk::testing;

fn started() -> testing::TestGadget<SystemCommandsGadget> {
    testing::start::<SystemCommandsGadget>().expect("the gadget starts")
}

/// A gadget started on a computer that offers `actions` only and has no dark
/// mode.
fn started_offering(actions: &[SystemAction]) -> testing::TestGadget<SystemCommandsGadget> {
    testing::start_with::<SystemCommandsGadget>(|fakes| {
        fakes.set_system_actions(actions);
        fakes.set_dark_mode(None);
    })
    .expect("the gadget starts")
}

/// What the launcher shows of one entry, and what Enter runs.
type Row = (
    String,
    String,
    String,
    String,
    Vec<String>,
    String,
    Command,
    bool,
);

fn rows(gadget: &testing::TestGadget<SystemCommandsGadget>) -> Vec<Row> {
    testing::catalog(gadget)
        .iter()
        .map(|item| {
            let run = item.actions().primary.clone().expect("Enter runs it");
            let Msg::Run(command) = run.command else {
                panic!("Enter runs the action: {:?}", run.command);
            };
            let Some(Icon::Hero(icon)) = item.icon_ref() else {
                panic!("a Hero icon: {:?}", item.icon_ref());
            };
            (
                item.key().to_owned(),
                item.title_text().to_owned(),
                item.subtitle_text().expect("a subtitle").to_owned(),
                icon.clone(),
                item.keyword_list()
                    .iter()
                    .map(|word| word.as_str().to_owned())
                    .collect(),
                run.label.clone().expect("a label"),
                command,
                run.destructive,
            )
        })
        .collect()
}

fn row(
    [id, title, subtitle, icon]: [&str; 4],
    keywords: &[&str],
    label: &str,
    command: Command,
    destructive: bool,
) -> Row {
    (
        id.to_owned(),
        title.to_owned(),
        subtitle.to_owned(),
        icon.to_owned(),
        keywords.iter().map(|&word| word.to_owned()).collect(),
        label.to_owned(),
        command,
        destructive,
    )
}

/// The launcher's history counts uses by the ids, and the user knows the
/// titles, icons and keywords, so all of them stay as they are.
#[test]
fn the_catalog_holds_an_entry_for_each_action_in_its_order() {
    use Command::System as A;
    use SystemAction as S;

    assert_eq!(
        rows(&started()),
        [
            row(
                [
                    "lock-screen",
                    "Lock Screen",
                    "Lock this computer",
                    "lock-closed"
                ],
                &["lock", "screen", "security"],
                "Lock",
                A(S::LockScreen),
                false,
            ),
            row(
                ["sleep", "Sleep", "Put this computer to sleep", "moon"],
                &["sleep", "suspend"],
                "Sleep",
                A(S::Sleep),
                false,
            ),
            row(
                ["restart", "Restart", "Restart this computer", "arrow-path"],
                &["restart", "reboot"],
                "Restart",
                A(S::Restart),
                true,
            ),
            row(
                ["shutdown", "Shut Down", "Shut down this computer", "power"],
                &["shutdown", "power off", "turn off"],
                "Shut Down",
                A(S::ShutDown),
                true,
            ),
            row(
                [
                    "log-out",
                    "Log Out",
                    "Log out of this user account",
                    "arrow-right-on-rectangle",
                ],
                &["log out", "logout", "sign out"],
                "Log Out",
                A(S::LogOut),
                true,
            ),
            row(
                [
                    "toggle-appearance",
                    "Toggle Dark / Light Mode",
                    "Switch system appearance between dark and light",
                    "moon",
                ],
                &[
                    "dark mode",
                    "dark",
                    "light mode",
                    "light",
                    "bright",
                    "night",
                    "appearance",
                ],
                "Toggle",
                Command::ToggleDarkMode,
                false,
            ),
            row(
                [
                    "empty-trash",
                    "Empty Trash",
                    "Permanently delete all items in the Trash",
                    "trash",
                ],
                &["trash", "empty", "bin", "delete"],
                "Empty",
                A(S::EmptyTrash),
                true,
            ),
            row(
                [
                    "start-screen-saver",
                    "Start Screen Saver",
                    "Activate the screen saver",
                    "tv",
                ],
                &["screensaver", "screen saver"],
                "Start",
                A(S::StartScreenSaver),
                false,
            ),
            row(
                [
                    "eject-disc",
                    "Eject Disc",
                    "Eject the optical disc",
                    "arrow-up-on-square",
                ],
                &["eject", "disc", "disk", "optical"],
                "Eject",
                A(S::EjectDisc),
                false,
            ),
        ]
    );
}

#[test]
fn the_catalog_lists_only_what_the_computer_offers() {
    let gadget = started_offering(&[SystemAction::EmptyTrash, SystemAction::Sleep]);

    let ids: Vec<String> = rows(&gadget).into_iter().map(|row| row.0).collect();

    assert_eq!(ids, ["sleep", "empty-trash"]);
}

#[test]
fn a_computer_without_actions_has_no_entries() {
    assert!(testing::catalog(&started_offering(&[])).is_empty());
}

#[test]
fn the_launcher_stays_until_the_system_took_the_action_on() {
    let mut gadget = started();

    let started = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(Command::System(SystemAction::Sleep))),
    );
    assert!(started.effects().is_empty(), "{:?}", started.effects());

    let ended = testing::answer_system_action(&mut gadget, "sleep", Ok(()));
    assert_eq!(ended.effects(), [Effect::Dismiss]);
}

#[test]
fn a_failed_action_says_why_and_keeps_the_launcher() {
    let mut gadget = started();
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(Command::System(SystemAction::EmptyTrash))),
    ));

    let ended = testing::answer_system_action(
        &mut gadget,
        "empty-trash",
        Err(SystemActionError::Failed("the Finder refused".to_owned())),
    );

    assert_eq!(
        ended.effects(),
        [Effect::Fail(
            "Could not run Empty Trash: the Finder refused".to_owned()
        )]
    );
}

#[test]
fn the_dark_mode_entry_switches_to_the_other_mode() {
    let mut gadget = testing::start_with::<SystemCommandsGadget>(|fakes| {
        fakes.set_dark_mode(Some(true));
    })
    .expect("the gadget starts");

    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(Command::ToggleDarkMode)),
    ));

    let ended = testing::answer_dark_mode(&mut gadget, "off", Ok(()));
    assert_eq!(ended.effects(), [Effect::Dismiss]);
}

#[test]
fn a_failed_dark_mode_change_says_why() {
    let mut gadget = started();
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(Command::ToggleDarkMode)),
    ));

    let ended = testing::answer_dark_mode(
        &mut gadget,
        "on",
        Err(DarkModeError::Failed("not allowed".to_owned())),
    );

    assert_eq!(
        ended.effects(),
        [Effect::Fail(
            "Could not run Toggle Dark / Light Mode: not allowed".to_owned()
        )]
    );
}
