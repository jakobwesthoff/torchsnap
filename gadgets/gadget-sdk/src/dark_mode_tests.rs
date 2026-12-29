// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

use super::*;
use crate::testing::{self, Fakes, RequestKind};
use crate::{Cmd, Effect, Gadget, GadgetEvent, StartContext};

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Msg {
    Set(bool),
    Toggle,
    Done(Option<String>),
}

struct Switcher;

crate::wire_gadget!(SwitcherWiring for Switcher);

impl Gadget for Switcher {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        let done = |outcome: Result<(), RequestError<DarkModeError>>| {
            Msg::Done(outcome.err().map(|error| error.to_string()))
        };
        match event {
            GadgetEvent::Msg(Msg::Set(enabled)) => {
                Cmd::task("set", async move { done(set(enabled).await) })
            }
            GadgetEvent::Msg(Msg::Toggle) => {
                Cmd::task("toggle", async move { done(toggle().await) })
            }
            GadgetEvent::Msg(Msg::Done(None)) => Cmd::dismiss(),
            GadgetEvent::Msg(Msg::Done(Some(why))) => Cmd::show_message(why),
            _ => Cmd::none(),
        }
    }
}

/// The targets of the pending changes.
fn changes() -> Vec<String> {
    testing::pending()
        .into_iter()
        .filter(|request| request.kind == RequestKind::DarkMode)
        .map(|request| request.target)
        .collect()
}

#[test]
fn a_set_asks_for_that_value_and_waits_for_the_system() {
    for (enabled, target) in [(true, "on"), (false, "off")] {
        let mut gadget = testing::start::<Switcher>().expect("starts");

        let started = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Set(enabled)));
        assert!(started.effects().is_empty(), "{:?}", started.effects());
        assert_eq!(changes(), [target]);

        let done = testing::answer_dark_mode(&mut gadget, 0, Ok(()));
        assert_eq!(done.effects(), [Effect::Dismiss]);
    }
}

#[test]
fn a_toggle_sets_the_opposite_of_what_is_on() {
    for (current, target) in [(true, "off"), (false, "on")] {
        let mut gadget = testing::start::<Switcher>().expect("starts");
        Fakes::current().set_dark_mode(Some(current));
        assert_eq!(get(), Some(current));

        drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::Toggle)));

        assert_eq!(changes(), [target]);
    }
}

#[test]
fn a_toggle_without_a_readable_dark_mode_changes_nothing() {
    let mut gadget = testing::start::<Switcher>().expect("starts");
    Fakes::current().set_dark_mode(None);

    let refused = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Toggle));

    assert_eq!(
        refused.effects(),
        [Effect::ShowMessage(
            "request not started: dark mode cannot be read on this computer".to_owned()
        )]
    );
    assert!(testing::pending().is_empty());
}

#[test]
fn a_failed_change_reports_what_the_system_said() {
    let mut gadget = testing::start::<Switcher>().expect("starts");
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Set(true)),
    ));

    let failed = testing::answer_dark_mode(
        &mut gadget,
        "on",
        Err(DarkModeError::Failed("refused".to_owned())),
    );

    assert_eq!(
        failed.effects(),
        [Effect::ShowMessage("refused".to_owned())]
    );
}
