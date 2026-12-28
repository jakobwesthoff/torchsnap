// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Mutex;

use super::*;
use torchsnap_gadget_services::host_api::commands::types::Action;

const EVERY_ACTION: [SystemAction; 9] = [
    SystemAction::LockScreen,
    SystemAction::Sleep,
    SystemAction::Restart,
    SystemAction::ShutDown,
    SystemAction::LogOut,
    SystemAction::ToggleDarkMode,
    SystemAction::EmptyTrash,
    SystemAction::StartScreenSaver,
    SystemAction::EjectDisc,
];

/// Offers the actions a test gives it, records each run and fails the
/// runs when told to.
struct FakeActions {
    available: Vec<SystemAction>,
    ran: Mutex<Vec<SystemAction>>,
    fail_with: Option<&'static str>,
}

impl FakeActions {
    fn offering(available: &[SystemAction]) -> Arc<Self> {
        Arc::new(Self {
            available: available.to_vec(),
            ran: Mutex::new(Vec::new()),
            fail_with: None,
        })
    }

    fn failing(available: &[SystemAction], message: &'static str) -> Arc<Self> {
        Arc::new(Self {
            available: available.to_vec(),
            ran: Mutex::new(Vec::new()),
            fail_with: Some(message),
        })
    }

    fn ran(&self) -> Vec<SystemAction> {
        self.ran.lock().expect("not poisoned").clone()
    }
}

impl SystemActions for FakeActions {
    fn available(&self) -> Vec<SystemAction> {
        self.available.clone()
    }

    fn run(&self, action: SystemAction) -> anyhow::Result<()> {
        self.ran.lock().expect("not poisoned").push(action);
        match self.fail_with {
            Some(message) => anyhow::bail!(message),
            None => Ok(()),
        }
    }
}

fn gadget_with(actions: Arc<FakeActions>) -> SystemCommandsGadget {
    let caps = Arc::new(ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    });
    SystemCommandsGadget::new(caps, actions)
}

fn entry_ids(gadget: &SystemCommandsGadget) -> Vec<String> {
    Search::entries(gadget)
        .into_iter()
        .map(|entry| entry.id.as_str().to_owned())
        .collect()
}

#[test]
fn run_on_enter_puts_the_command_id_in_the_primary_slot() {
    let actions = run_on_enter("sleep", "Sleep");
    assert_eq!(
        actions.primary,
        Some(Action::labeled("Sleep", RunCommand("sleep".into())))
    );
    assert_eq!(actions.iter().count(), 1);
}

/// The launcher's history counts uses by these ids, so they stay as
/// they are.
#[test]
fn every_action_keeps_its_command_id() {
    let ids: Vec<&str> = EVERY_ACTION.into_iter().map(command_id).collect();

    assert_eq!(
        ids,
        [
            "lock-screen",
            "sleep",
            "restart",
            "shutdown",
            "log-out",
            "toggle-appearance",
            "empty-trash",
            "start-screen-saver",
            "eject-disc",
        ]
    );
}

#[test]
fn the_entries_are_the_available_actions_in_their_order() {
    let gadget = gadget_with(FakeActions::offering(&[
        SystemAction::EmptyTrash,
        SystemAction::LockScreen,
    ]));

    assert_eq!(entry_ids(&gadget), ["empty-trash", "lock-screen"]);
}

#[test]
fn a_system_without_actions_lists_no_entries() {
    let gadget = gadget_with(FakeActions::offering(&[]));

    assert!(Search::entries(&gadget).is_empty());
}

#[test]
fn an_entry_carries_its_texts_and_runs_its_command_on_enter() {
    let gadget = gadget_with(FakeActions::offering(&[SystemAction::Sleep]));

    let [entry]: [CatalogEntry<RunCommand>; 1] =
        Search::entries(&gadget).try_into().expect("one entry");

    assert_eq!(entry.id, "sleep");
    assert_eq!(entry.title, "Sleep");
    assert_eq!(entry.subtitle.as_deref(), Some("Put this Mac to sleep"));
    assert_eq!(entry.icon, Some(Icon::HeroIcon("moon".into())));
    assert_eq!(entry.keywords, ["sleep", "suspend"]);
    assert_eq!(entry.actions, run_on_enter("sleep", "Sleep"));
}

/// Restart, Shut Down, Log Out and Empty Trash cannot be taken back,
/// so the launcher asks first when the user turned that on.
#[test]
fn the_commands_that_cannot_be_undone_are_destructive() {
    let gadget = gadget_with(FakeActions::offering(&EVERY_ACTION));

    let destructive: Vec<String> = Search::entries(&gadget)
        .into_iter()
        .filter(|entry| entry.actions.iter().any(|(_, action)| action.destructive))
        .map(|entry| entry.id.as_str().to_owned())
        .collect();

    assert_eq!(
        destructive,
        ["restart", "shutdown", "log-out", "empty-trash"]
    );
}

#[test]
fn executing_an_entry_runs_its_action_and_closes_the_launcher() {
    let actions = FakeActions::offering(&EVERY_ACTION);
    let gadget = gadget_with(actions.clone());

    for id in [
        "lock-screen",
        "sleep",
        "restart",
        "shutdown",
        "log-out",
        "toggle-appearance",
        "empty-trash",
        "start-screen-saver",
        "eject-disc",
    ] {
        let outcome =
            Search::execute(&gadget, RunCommand(id.into()), None).expect("the action runs");
        assert_eq!(outcome, NativeOutcome::dismiss(), "{id}");
    }

    assert_eq!(actions.ran(), EVERY_ACTION);
}

#[test]
fn a_failing_action_fails_the_command_with_the_systems_words() {
    let actions = FakeActions::failing(&[SystemAction::Sleep], "UserSession::sleep failed");
    let gadget = gadget_with(actions);

    let error =
        Search::execute(&gadget, RunCommand("sleep".into()), None).expect_err("the action fails");

    assert_eq!(format!("{error:#}"), "UserSession::sleep failed");
}

#[test]
fn execute_rejects_an_unknown_id() {
    let actions = FakeActions::offering(&EVERY_ACTION);
    let gadget = gadget_with(actions.clone());

    let error = Search::execute(&gadget, RunCommand("gone".into()), None).expect_err("unknown");

    assert_eq!(error.to_string(), "unknown system command: gone");
    assert!(actions.ran().is_empty());
}

#[test]
fn execute_rejects_an_action_this_system_does_not_have() {
    let actions = FakeActions::offering(&[SystemAction::LockScreen]);
    let gadget = gadget_with(actions.clone());

    let error =
        Search::execute(&gadget, RunCommand("eject-disc".into()), None).expect_err("not available");

    assert_eq!(error.to_string(), "unknown system command: eject-disc");
    assert!(actions.ran().is_empty());
}
