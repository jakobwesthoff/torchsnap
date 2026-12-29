// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};
use torchsnap_ui_kit::LaunchableIcon;

use super::*;
use crate::testing::{self, Fakes, Opened, RequestKind};
use crate::{Cmd, Effect, Gadget, GadgetEvent, StartContext};

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Msg {
    List(LaunchableKind),
    Listed(Result<Vec<Launchable>, String>),
    Open(LaunchableKind, String),
}

struct Lister;

crate::wire_gadget!(ListerWiring for Lister);

impl Gadget for Lister {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::List(kind)) => Cmd::task("list", async move {
                Msg::Listed(list(kind).await.map_err(|error| error.to_string()))
            }),
            GadgetEvent::Msg(Msg::Listed(Ok(found))) => Cmd::show_message(format!("{found:?}")),
            GadgetEvent::Msg(Msg::Listed(Err(why))) => Cmd::show_message(why),
            GadgetEvent::Msg(Msg::Open(kind, id)) => match open(kind, &id) {
                Ok(()) => Cmd::dismiss(),
                Err(why) => Cmd::show_message(why.to_string()),
            },
            _ => Cmd::none(),
        }
    }
}

const KINDS: [LaunchableKind; 2] = [LaunchableKind::Application, LaunchableKind::SettingsPane];

/// The targets of the pending lists.
fn lists() -> Vec<String> {
    testing::pending()
        .into_iter()
        .filter(|request| request.kind == RequestKind::Launchables)
        .map(|request| request.target)
        .collect()
}

#[test]
fn a_list_asks_for_its_kind_and_hands_over_what_the_host_found() {
    let notes = Launchable {
        id: "id".to_owned(),
        name: "Notes".to_owned(),
        keywords: vec!["text".to_owned()],
        path: Some("/notes".to_owned()),
        icon: LaunchableIcon::new("reference"),
    };
    for kind in KINDS {
        let mut gadget = testing::start::<Lister>().expect("starts");

        drop(testing::update(
            &mut gadget,
            GadgetEvent::Msg(Msg::List(kind)),
        ));
        assert_eq!(lists(), [kind.name()]);

        let listed = testing::answer_launchables(&mut gadget, kind.name(), Ok(vec![notes.clone()]));
        assert_eq!(
            listed.effects(),
            [Effect::ShowMessage(format!("{:?}", [&notes]))]
        );
    }
}

#[test]
fn a_failed_list_reports_what_the_host_said() {
    let mut gadget = testing::start::<Lister>().expect("starts");
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::List(LaunchableKind::Application)),
    ));

    let failed = testing::answer_launchables(
        &mut gadget,
        0,
        Err(LaunchablesError::Other("no folders".to_owned())),
    );

    assert_eq!(
        failed.effects()[..],
        [Effect::ShowMessage("no folders".to_owned())]
    );
}

#[test]
fn an_open_reaches_the_host_with_kind_and_id() {
    let mut gadget = testing::start::<Lister>().expect("starts");

    let opened = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Open(LaunchableKind::SettingsPane, "abc".to_owned())),
    );

    assert_eq!(opened.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [Opened::Launchable {
            kind: LaunchableKind::SettingsPane,
            id: "abc".to_owned(),
        }]
    );
}

#[test]
fn an_open_fails_once_the_test_switched_the_opener_to_fail() {
    let mut gadget = testing::start::<Lister>().expect("starts");
    Fakes::current().fail_opener(true);

    let failed = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Msg::Open(LaunchableKind::Application, "abc".to_owned())),
    );

    assert!(matches!(
        failed.effects()[..],
        [Effect::ShowMessage(ref why)] if why.contains("switched")
    ));
    assert!(Fakes::current().opened().is_empty());
}
