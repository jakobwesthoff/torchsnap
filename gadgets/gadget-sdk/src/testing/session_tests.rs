// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The harness for views: `testing::open` and the session it returns.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, Sub, View, ui};
use torchsnap_gadget_ui_host::model::DiagnosticKind;
use torchsnap_ui_kit::Slot;

use crate::testing;
use crate::{Gadget, GadgetEvent, StartContext, ThenReply, ViewExt, time};

struct Tasks {
    done: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum TasksMsg {
    Finish(String),
    Later,
    Slept,
    /// Ask the launcher for the view of this name.
    Show(String),
}

impl Gadget for Tasks {
    type Msg = TasksMsg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<TasksMsg>), String> {
        Ok((Tasks { done: Vec::new() }, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<TasksMsg>) -> Cmd<TasksMsg> {
        match event {
            GadgetEvent::Msg(TasksMsg::Finish(task)) => {
                self.done.push(task);
                Cmd::none()
            }
            GadgetEvent::Msg(TasksMsg::Later) => Cmd::task("later", async {
                let _ = time::sleep(Duration::from_secs(5)).await;
                TasksMsg::Slept
            }),
            GadgetEvent::Msg(TasksMsg::Show(view)) => {
                Cmd::open_view(torchsnap_gadget_ui::ViewRequest::named(view))
            }
            _ => Cmd::none(),
        }
    }
}

/// A checklist: the current task as an inline, the done ones below.
struct Checklist {
    query: String,
    done: Vec<String>,
    mistake: Option<Mistake>,
    /// A list built in `update` and shown by `view`, which never gets the
    /// host's window.
    prebuilt: Option<ui::Node<ChecklistMsg>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Mistake {
    /// Two status lines, which the host refuses.
    TwoStatus,
    /// Settings from a timer, which the host drops.
    SettingsOnTick,
    /// A long list built in `update`, outside the view's window.
    ListInUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ChecklistMsg {
    Finish,
    Later,
    Spawn,
    Settings,
    /// An effect kind the host does not know, which it drops.
    Extend,
    Copy(String),
    Make(Mistake),
    Tick,
    /// Open the view of this name, from the view.
    Show(String),
}

impl View for Checklist {
    const NAME: &'static str = "checklist";
    type Context = Tasks;
    type Msg = ChecklistMsg;

    fn open(tasks: &Tasks, request: OpenRequest) -> Result<(Self, Cmd<ChecklistMsg>), String> {
        Ok((
            Checklist {
                query: request.query,
                done: tasks.done.clone(),
                mistake: None,
                prebuilt: None,
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, tasks: &Tasks, event: Event<ChecklistMsg>) -> Cmd<ChecklistMsg> {
        match event {
            Event::Query(query) => {
                self.query = query;
                Cmd::none()
            }
            Event::Msg(ChecklistMsg::Finish) => {
                let task = self.query.clone();
                self.done.push(task.clone());
                Self::to_gadget(TasksMsg::Finish(task))
            }
            Event::Msg(ChecklistMsg::Later) => crate::to_gadget::<Tasks, _>(TasksMsg::Later),
            Event::Msg(ChecklistMsg::Spawn) => Cmd::task("mine", async { ChecklistMsg::Tick }),
            Event::Msg(ChecklistMsg::Settings) => Cmd::open_settings(),
            Event::Msg(ChecklistMsg::Extend) => Cmd::extension("from-the-future", Vec::new()),
            Event::Msg(ChecklistMsg::Copy(text)) => {
                crate::clipboard::write_text(&text).ok();
                Cmd::dismiss()
            }
            Event::Msg(ChecklistMsg::Show(view)) => {
                Cmd::open_view(torchsnap_gadget_ui::ViewRequest::named(view))
            }
            Event::Msg(ChecklistMsg::Make(Mistake::ListInUpdate)) => {
                let names: Vec<String> = (0..400).map(|n| format!("task {n}")).collect();
                self.prebuilt = Some(
                    ui::list("Many")
                        .items(
                            &names,
                            |name| name.as_str(),
                            |name| ui::item(name.as_str(), name.as_str()),
                        )
                        .into(),
                );
                Cmd::none()
            }
            Event::Msg(ChecklistMsg::Make(mistake)) => {
                self.mistake = Some(mistake);
                Cmd::none()
            }
            Event::Msg(ChecklistMsg::Tick) if self.mistake == Some(Mistake::SettingsOnTick) => {
                Cmd::open_settings()
            }
            Event::Selected { .. } => {
                self.done = tasks.done.clone();
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<ChecklistMsg> {
        if let Some(prebuilt) = &self.prebuilt {
            return prebuilt.clone();
        }
        let mut stack = ui::vstack();
        if !self.query.is_empty() {
            stack = stack.child(
                ui::inline(
                    "current",
                    self.query.as_str(),
                    ui::text(self.query.as_str()),
                )
                .primary("Finish", ChecklistMsg::Finish),
            );
        }
        stack = stack.child(ui::status(format!("{} done", self.done.len())));
        if self.mistake == Some(Mistake::TwoStatus) {
            stack = stack.child(ui::status("again"));
        }
        stack
            .child(
                ui::list("Done")
                    .items(
                        &self.done,
                        |task| task.as_str(),
                        |task| {
                            ui::item(task.as_str(), task.as_str())
                                .subtitle("finished")
                                .copy(ChecklistMsg::Copy(task.clone()))
                        },
                    )
                    .empty(ui::empty("Nothing done yet")),
            )
            .into()
    }

    fn subscriptions(&self) -> Sub<ChecklistMsg> {
        if self.mistake == Some(Mistake::SettingsOnTick) {
            Sub::every("clock", Duration::from_secs(1), ChecklistMsg::Tick)
        } else {
            Sub::none()
        }
    }
}

crate::wire_gadget!(TasksWiring for Tasks, views: [Checklist]);

fn session(query: &str) -> testing::TestSession<Checklist> {
    let tasks = testing::start::<Tasks>().expect("starts");
    testing::open::<Checklist>(&tasks, OpenRequest::new(query)).expect("opens")
}

#[test]
fn query_sends_query_changed() {
    let mut checklist = session("");
    assert!(checklist.tree().inline().is_none());
    let cmd = checklist.query("water plants");
    assert_eq!(cmd.effects(), []);
    assert_eq!(
        checklist.tree().inline().expect("the current task").title(),
        "water plants"
    );
}

#[test]
fn run_slot_runs_the_stop_action_as_the_user() {
    let mut checklist = session("water plants");
    let _ = checklist.run_slot("current", Slot::Primary);
    assert_eq!(checklist.item_keys(), ["water plants"]);
    assert_eq!(checklist.tree().status(), Some("1 done"));

    let cmd = checklist.run_slot("water plants", Slot::Copy);
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some("water plants"));
}

#[test]
fn to_gadget_reaches_the_gadget_and_its_tasks_run_after_the_call() {
    let mut tasks = testing::start::<Tasks>().expect("starts");
    let mut checklist =
        testing::open::<Checklist>(&tasks, OpenRequest::new("water plants")).expect("opens");
    let _ = checklist.run_slot("current", Slot::Primary);
    let done = testing::with_gadget(&mut tasks, |tasks| tasks.done.clone());
    assert_eq!(done, ["water plants"]);

    // The gadget's sleep starts in the gadget-scope call that follows the
    // view's, which the harness makes as the host does.
    let cmd = checklist.send(ChecklistMsg::Later);
    assert_eq!(cmd.effects(), []);
    assert_eq!(testing::pending().len(), 1);
}

#[test]
fn the_empty_state_and_the_outline_follow_the_tree() {
    let mut checklist = session("");
    assert_eq!(checklist.outline(), ["option \"Nothing done yet\" 1 of 1"]);
    let _ = checklist.query("water plants");
    let _ = checklist.run_slot("current", Slot::Primary);
    assert_eq!(
        checklist.outline(),
        [
            "option \"water plants\" 1 of 2",
            "option \"water plants, finished\" 2 of 2"
        ]
    );
}

#[test]
#[should_panic(expected = "the host repairs the tree of the view checklist: DuplicateKey")]
fn a_view_tree_the_host_repairs_fails_the_test() {
    let mut checklist = session("water plants");
    let _ = checklist.run_slot("current", Slot::Primary);
    let _ = checklist.run_slot("current", Slot::Primary);
}

#[test]
#[should_panic(expected = "the tree of the view checklist holds an inert slot")]
fn testing_fails_a_tree_with_an_inert_slot() {
    let mut checklist = session("water plants");
    testing::Fakes::current().allow_repairs(true);
    let _ = checklist.run_slot("current", Slot::Primary);
    let _ = checklist.run_slot("current", Slot::Primary);
}

#[test]
fn an_item_the_host_cannot_use_is_an_inert_slot_of_the_list() {
    let mut checklist = session("water plants");
    testing::Fakes::current().allow_repairs(true);
    testing::Fakes::current().allow_inert_slots(true);
    let _ = checklist.run_slot("current", Slot::Primary);
    let _ = checklist.run_slot("current", Slot::Primary);

    let repairs = testing::repairs();
    assert_eq!(repairs.len(), 1, "{repairs:?}");
    assert_eq!(repairs[0].tree, "the tree of the view checklist");
    assert_eq!(repairs[0].diagnostic.kind, DiagnosticKind::DuplicateKey);

    assert_eq!(checklist.slots().len(), 2, "the second task repeats a key");
    assert!(checklist.slots()[1].item().is_none());
    assert_eq!(checklist.item_keys(), ["water plants"]);
    assert_eq!(checklist.item_titles(), ["water plants"]);
    assert_eq!(
        checklist.outline(),
        [
            "option \"water plants\" 1 of 3",
            "option \"water plants, finished\" 2 of 3",
            "option \"Item not shown\" 3 of 3"
        ]
    );
}

#[test]
#[should_panic(expected = "the host refuses the tree of the view checklist (MisplacedKind)")]
fn testing_open_validates_every_tree_and_fails_on_a_refusal() {
    let mut checklist = session("");
    let _ = checklist.send(ChecklistMsg::Make(Mistake::TwoStatus));
}

#[test]
#[should_panic(
    expected = "the host drops the open-settings effect of the view checklist after a timer"
)]
fn an_effect_the_host_drops_fails_the_test() {
    let mut checklist = session("");
    let _ = checklist.send(ChecklistMsg::Make(Mistake::SettingsOnTick));
    let _ = checklist.tick("clock");
}

#[test]
#[should_panic(
    expected = "the host drops the extension effect of the view checklist after a user action"
)]
fn an_extension_the_host_does_not_know_fails_the_test() {
    let mut checklist = session("");
    let _ = checklist.send(ChecklistMsg::Extend);
}

#[test]
fn a_user_action_may_open_settings() {
    let mut checklist = session("");
    let cmd = checklist.send(ChecklistMsg::Settings);
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

#[test]
fn a_task_from_a_view_runs_and_its_message_reaches_the_view() {
    let mut checklist = session("");
    let cmd = checklist.send(ChecklistMsg::Spawn);
    assert_eq!(cmd.effects(), []);
}

#[test]
fn testing_open_keeps_the_fakes() {
    let tasks = testing::start::<Tasks>().expect("starts");
    crate::clipboard::write_text("kept").ok();
    let _checklist = testing::open::<Checklist>(&tasks, OpenRequest::new("")).expect("opens");
    assert_eq!(testing::clipboard_text().as_deref(), Some("kept"));
}

#[test]
fn close_ends_the_session() {
    let checklist = session("");
    let id = checklist.id();
    checklist.close();
    assert_eq!(crate::views::session_view(id), None);
}

#[test]
fn subscriptions_are_the_view_s_own() {
    let mut checklist = session("");
    assert_eq!(checklist.subscriptions(), Sub::none());
    let _ = checklist.send(ChecklistMsg::Make(Mistake::SettingsOnTick));
    assert_eq!(checklist.subscriptions().entries().len(), 1);
}

/// A view of `Tasks` that its wiring does not list.
struct Stray;

impl View for Stray {
    const NAME: &'static str = "stray";
    type Context = Tasks;
    type Msg = ChecklistMsg;

    fn open(_tasks: &Tasks, _request: OpenRequest) -> Result<(Self, Cmd<ChecklistMsg>), String> {
        Ok((Stray, Cmd::none()))
    }

    fn update(&mut self, _tasks: &Tasks, _event: Event<ChecklistMsg>) -> Cmd<ChecklistMsg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Node<ChecklistMsg> {
        ui::vstack().into()
    }
}

#[test]
#[should_panic(
    expected = "the view stray is not one of the gadget's views: list it in define_gadget!(.., views: [..])"
)]
fn opening_a_view_the_gadget_does_not_list_fails_the_test() {
    let tasks = testing::start::<Tasks>().expect("starts");
    let _ = testing::open::<Stray>(&tasks, OpenRequest::new(""));
}

#[test]
fn a_view_may_open_a_view_of_its_gadget() {
    let mut checklist = session("");
    let cmd = checklist.send(ChecklistMsg::Show("checklist".into()));
    assert_eq!(
        cmd.effects(),
        [Effect::OpenView(torchsnap_gadget_ui::ViewRequest::named(
            "checklist"
        ))]
    );
}

#[test]
#[should_panic(
    expected = "asked to open the view `elsewhere`, which the gadget does not define: list it in define_gadget!(.., views: [..])"
)]
fn a_view_that_opens_an_undefined_view_fails_the_test() {
    let mut checklist = session("");
    let _ = checklist.send(ChecklistMsg::Show("elsewhere".into()));
}

#[test]
#[should_panic(expected = "asked to open the view `elsewhere`, which the gadget does not define")]
fn a_gadget_that_opens_an_undefined_view_fails_the_test() {
    let mut tasks = testing::start::<Tasks>().expect("starts");
    let _ = testing::update(
        &mut tasks,
        GadgetEvent::Msg(TasksMsg::Show("elsewhere".into())),
    );
}

#[test]
fn a_gadget_may_open_one_of_its_views() {
    let mut tasks = testing::start::<Tasks>().expect("starts");
    let cmd = testing::update(
        &mut tasks,
        GadgetEvent::Msg(TasksMsg::Show("checklist".into())),
    );
    assert_eq!(cmd.effects().len(), 1);
}

/// Books on a shelf the gadget holds; its view lists them.
struct Shelf {
    books: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ShelfMsg {
    Remove(String),
}

impl Gadget for Shelf {
    type Msg = ShelfMsg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<ShelfMsg>), String> {
        let books = ["dune", "emma", "ulysses"].map(str::to_owned).to_vec();
        Ok((Shelf { books }, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<ShelfMsg>) -> Cmd<ShelfMsg> {
        if let GadgetEvent::Msg(ShelfMsg::Remove(book)) = event {
            self.books.retain(|kept| *kept != book);
        }
        Cmd::none()
    }
}

/// The shelf's books as the view last read them from the gadget.
struct Books {
    books: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum BooksMsg {
    Delete(String),
    Reload,
    /// A reply that asks for itself again.
    Again,
}

impl View for Books {
    const NAME: &'static str = "books";
    type Context = Shelf;
    type Msg = BooksMsg;

    fn open(shelf: &Shelf, _request: OpenRequest) -> Result<(Self, Cmd<BooksMsg>), String> {
        Ok((
            Books {
                books: shelf.books.clone(),
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, shelf: &Shelf, event: Event<BooksMsg>) -> Cmd<BooksMsg> {
        match event {
            Event::Msg(BooksMsg::Delete(book)) => {
                Self::to_gadget(ShelfMsg::Remove(book)).then(BooksMsg::Reload)
            }
            Event::Msg(BooksMsg::Reload) => {
                self.books = shelf.books.clone();
                Cmd::none()
            }
            Event::Msg(BooksMsg::Again) => Cmd::none().then(BooksMsg::Again),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<BooksMsg> {
        ui::list("Books")
            .items(
                &self.books,
                |book| book.as_str(),
                |book| {
                    ui::item(book.as_str(), book.as_str()).delete(BooksMsg::Delete(book.clone()))
                },
            )
            .into()
    }
}

crate::wire_gadget!(ShelfWiring for Shelf, views: [Books]);

#[test]
fn a_reply_after_to_gadget_shows_what_the_gadget_did_in_the_same_call() {
    let shelf = testing::start::<Shelf>().expect("starts");
    let mut books = testing::open::<Books>(&shelf, OpenRequest::new("")).expect("opens");

    let _ = books.run_slot("dune", Slot::Delete);
    assert_eq!(
        books.item_keys(),
        ["emma", "ulysses"],
        "no wait for a notify"
    );

    // The next delete runs on the tree the first one sent.
    let _ = books.run_slot("emma", Slot::Delete);
    assert_eq!(books.item_keys(), ["ulysses"]);
}

#[test]
fn replies_that_keep_asking_for_replies_end_with_a_warning() {
    let shelf = testing::start::<Shelf>().expect("starts");
    let mut books = testing::open::<Books>(&shelf, OpenRequest::new("")).expect("opens");
    testing::Fakes::current().take_logs();

    let _ = books.send(BooksMsg::Again);

    let warned = testing::Fakes::current().take_logs().iter().any(|record| {
        record
            .message
            .contains("Dropped the replies of the view books after 16")
    });
    assert!(warned);
}

#[test]
fn a_long_list_built_outside_view_warns_and_fails_the_test() {
    let mut checklist = session("");
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        checklist.send(ChecklistMsg::Make(Mistake::ListInUpdate))
    }))
    .expect_err("the test fails");
    let message = failure
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(
        message.contains("the view checklist built a long list outside its view"),
        "{message}"
    );
    let warned = testing::Fakes::current()
        .take_logs()
        .into_iter()
        .any(|record| record.message.contains("outside its view"));
    assert!(warned, "the SDK writes a warning the gadget's log shows");
}
