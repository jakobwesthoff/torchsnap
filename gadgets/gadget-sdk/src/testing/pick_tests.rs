// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget that asks the user for a file: the pick is a pending request,
//! the test plays the user in the file panel, and the fake holds the
//! host's rules for the extension, the one open panel and the readers.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::Cmd;

use super::*;
use crate::filesystem::{self, PickError};
use crate::test_support::without_views;
use crate::{Gadget, GadgetEvent, RequestError, StartContext, StartError};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    /// Ask for a file with these extensions.
    Pick(Vec<String>),
    /// Give up waiting for the pick.
    GiveUp,
    Report(String),
    /// Ask for a file, then show a line.
    PickThenSay,
    Say,
}

thread_local! {
    static REPORTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Each pick is a task of its own, so that a second one does not replace
/// the first.
struct Picker {
    started: u32,
}

without_views!(Picker);

impl Picker {
    fn next_key(&mut self) -> String {
        self.started += 1;
        format!("pick-{}", self.started - 1)
    }
}

impl Gadget for Picker {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Picker { started: 0 }, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        let GadgetEvent::Msg(message) = event else {
            return Cmd::none();
        };
        match message {
            Msg::Pick(extensions) => Cmd::task(self.next_key(), async move {
                let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
                Msg::Report(match filesystem::pick_file(&extensions).await {
                    Ok(None) => "cancelled".to_owned(),
                    Ok(Some(picked)) => {
                        let head = picked.reader.read_at(0, 4).expect("the picked file reads");
                        format!(
                            "{} {} {}",
                            picked.name,
                            picked.size,
                            String::from_utf8_lossy(&head)
                        )
                    }
                    Err(RequestError::Rejected(StartError::Busy(why))) => format!("busy: {why}"),
                    Err(RequestError::Rejected(StartError::Denied(why))) => {
                        format!("denied: {why}")
                    }
                    Err(RequestError::Failed(PickError::WrongExtension(why))) => {
                        format!("wrong extension: {why}")
                    }
                    Err(other) => format!("other: {other:?}"),
                })
            }),
            Msg::GiveUp => Cmd::cancel(format!("pick-{}", self.started - 1)),
            Msg::Report(text) => {
                REPORTS.with_borrow_mut(|reports| reports.push(text));
                Cmd::none()
            }
            Msg::PickThenSay => Cmd::task(self.next_key(), async {
                drop(filesystem::pick_file(&["txt"]).await);
                Msg::Say
            }),
            Msg::Say => Cmd::show_message("picked"),
        }
    }
}

/// What the tasks reported since the last call, in order.
fn reported() -> Vec<String> {
    REPORTS.take()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn picking() -> TestGadget<Picker> {
    start_from::<Picker>(&fixture("grants-pick")).expect("the gadget starts")
}

fn ask(gadget: &mut TestGadget<Picker>, extensions: &[&str]) -> Cmd<Msg> {
    let extensions = extensions.iter().map(|e| (*e).to_owned()).collect();
    update(gadget, GadgetEvent::Msg(Msg::Pick(extensions)))
}

fn words() -> ChosenFile {
    ChosenFile::new("de-en.txt", "Abcdef")
}

#[test]
fn a_pick_waits_as_a_pending_request_of_its_own_kind() {
    let mut gadget = picking();

    drop(ask(&mut gadget, &["txt", "gz"]));

    let waiting = pending();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].kind, RequestKind::Pick);
    assert_eq!(waiting[0].target, "txt, gz");
    assert_eq!(waiting[0].to_string(), "pick-file txt, gz");
}

#[test]
fn the_chosen_file_arrives_as_a_reader_with_its_name_and_size() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt"]));

    drop(answer_pick(&mut gadget, 0, Ok(Some(words()))));

    assert_eq!(reported(), ["de-en.txt 6 Abcd"]);
    assert!(pending().is_empty());
}

#[test]
fn a_cancelled_panel_resolves_to_none() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt"]));

    drop(answer_pick(&mut gadget, 0, Ok(None)));

    assert_eq!(reported(), ["cancelled"]);
}

#[test]
fn the_host_checks_the_last_extension_whatever_its_case() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["gz"]));
    drop(answer_pick(
        &mut gadget,
        0,
        Ok(Some(ChosenFile::new("DE-EN.TXT.GZ", "x"))),
    ));
    let archive = reported();
    drop(ask(&mut gadget, &["txt"]));
    drop(answer_pick(
        &mut gadget,
        0,
        Ok(Some(ChosenFile::new("de-en.txt.gz", "x"))),
    ));
    let inner = reported();

    assert_eq!(archive, ["DE-EN.TXT.GZ 1 x"]);
    assert_eq!(inner, ["wrong extension: de-en.txt.gz is not a .txt file"]);
}

#[test]
fn the_refusal_names_every_extension_the_gadget_asked_for() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt", "gz"]));

    drop(answer_pick(
        &mut gadget,
        0,
        Ok(Some(ChosenFile::new("notes.pdf", "x"))),
    ));

    assert_eq!(
        reported(),
        ["wrong extension: notes.pdf is not a .txt or .gz file"]
    );
}

#[test]
fn an_empty_list_takes_any_file_and_a_bare_name_fails_a_listed_one() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &[]));
    drop(answer_pick(
        &mut gadget,
        0,
        Ok(Some(ChosenFile::new("README", "x"))),
    ));
    let any = reported();
    drop(ask(&mut gadget, &["txt"]));
    drop(answer_pick(
        &mut gadget,
        0,
        Ok(Some(ChosenFile::new("README", "x"))),
    ));
    let bare = reported();

    assert_eq!(any, ["README 1 x"]);
    assert_eq!(bare, ["wrong extension: README is not a .txt file"]);
}

#[test]
fn a_panel_that_failed_reaches_the_task_as_the_hosts_error() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt"]));

    drop(answer_pick(
        &mut gadget,
        0,
        Err(PickError::Other("no display".into())),
    ));

    assert_eq!(reported(), ["other: Failed(Other(\"no display\"))"]);
}

#[test]
fn a_second_pick_is_busy_while_the_panel_is_open() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt"]));

    drop(ask(&mut gadget, &["txt"]));

    assert_eq!(reported(), ["busy: a file panel is open already"]);
    assert_eq!(pending().len(), 1, "only the first panel waits");
}

#[test]
fn a_panel_the_gadget_gave_up_on_stays_open_until_the_user_answers_it() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt"]));
    drop(update(&mut gadget, GadgetEvent::Msg(Msg::GiveUp)));
    assert!(pending().is_empty(), "the request is cancelled");
    assert!(Fakes::current().pick_panel_is_open());

    drop(ask(&mut gadget, &["txt"]));
    assert_eq!(reported(), ["busy: a file panel is open already"]);

    Fakes::current().close_pick_panel();
    drop(ask(&mut gadget, &["txt"]));
    assert_eq!(pending().len(), 1, "the gadget may ask again");
}

#[test]
fn the_panel_is_free_again_once_the_user_answered() {
    let mut gadget = picking();
    drop(ask(&mut gadget, &["txt"]));
    drop(answer_pick(&mut gadget, 0, Ok(None)));

    drop(ask(&mut gadget, &["txt"]));

    assert_eq!(pending().len(), 1);
}

#[test]
fn a_gadget_without_the_pick_grant_is_denied_when_it_asks() {
    let mut gadget = start_from::<Picker>(&fixture("grants-read-only")).expect("starts");

    drop(ask(&mut gadget, &["txt"]));

    assert_eq!(
        reported(),
        ["denied: the manifest of the gadget does not set permissions.filesystem pick"]
    );
    assert!(!Fakes::current().pick_panel_is_open());
}

#[test]
fn a_refusal_the_test_injects_reaches_the_task_and_opens_no_panel() {
    let mut gadget = picking();
    Fakes::current().refuse_next_start(RequestKind::Pick, StartError::Busy("test".into()));

    drop(ask(&mut gadget, &["txt"]));

    assert_eq!(reported(), ["busy: test"]);
}

/// The host counts the user's recent action as over once a panel was open.
#[test]
#[should_panic(
    expected = "the gadget asked for the `show-message` effect at the task message without a stamp entry point"
)]
fn a_message_after_a_pick_fails_the_test_as_the_host_drops_it() {
    let mut gadget = picking();
    drop(update(&mut gadget, GadgetEvent::Msg(Msg::PickThenSay)));

    drop(answer_pick(&mut gadget, 0, Ok(None)));
}
