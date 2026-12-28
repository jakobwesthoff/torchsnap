// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::testing::{self, Fakes};
use crate::{Cmd, Gadget, GadgetEvent, StartContext};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Msg {
    Run(SystemAction),
    Done(Option<String>),
}

struct Runner;

crate::wire_gadget!(RunnerWiring for Runner);

impl Gadget for Runner {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Run(action)) => Cmd::task("action", async move {
                Msg::Done(run(action).await.err().map(|error| error.to_string()))
            }),
            GadgetEvent::Msg(Msg::Done(None)) => Cmd::dismiss(),
            GadgetEvent::Msg(Msg::Done(Some(why))) => Cmd::show_message(why),
            _ => Cmd::none(),
        }
    }
}

#[test]
fn each_action_keeps_its_case_and_its_name_through_the_wit() {
    for action in EVERY_ACTION {
        assert_eq!(SystemAction::from(wit::SystemAction::from(action)), action);
    }
    assert_eq!(EVERY_ACTION.map(SystemAction::name)[3], "shut-down");
}

#[test]
fn available_lists_what_the_computer_offers() {
    let mut gadget = testing::start::<Runner>().expect("starts");
    Fakes::current().set_system_actions(&[SystemAction::Sleep]);

    assert_eq!(available(), [SystemAction::Sleep]);
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(SystemAction::Sleep)),
    ));
}

#[test]
fn a_run_waits_for_the_system_and_reports_what_it_said() {
    let mut gadget = testing::start::<Runner>().expect("starts");

    let started = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Run(SystemAction::Sleep)));
    assert!(started.effects().is_empty(), "{:?}", started.effects());
    let done = testing::answer_system_action(&mut gadget, 0, Ok(()));
    assert_eq!(done.effects(), [crate::Effect::Dismiss]);

    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(SystemAction::Restart)),
    ));
    let failed = testing::answer_system_action(
        &mut gadget,
        0,
        Err(SystemActionError::Failed("refused".to_owned())),
    );
    assert_eq!(
        failed.effects(),
        [crate::Effect::ShowMessage("refused".to_owned())]
    );
}

#[test]
fn a_run_the_computer_does_not_offer_is_rejected() {
    let mut gadget = testing::start::<Runner>().expect("starts");
    Fakes::current().set_system_actions(&[]);

    let refused = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Run(SystemAction::EjectDisc)),
    );

    assert_eq!(
        refused.effects(),
        [crate::Effect::ShowMessage(
            "request not started: this computer does not offer eject-disc".to_owned()
        )]
    );
}
