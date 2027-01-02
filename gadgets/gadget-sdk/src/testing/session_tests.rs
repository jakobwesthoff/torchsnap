// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The harness for views: `testing::open` and the session it returns.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, Sub, View, ui};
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

/// A checklist: the current task as an actionable, the done ones below.
struct Checklist {
    query: String,
    done: Vec<String>,
    mistake: Option<Mistake>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Mistake {
    /// Two overlays, which the host refuses: one is open at a time.
    TwoOverlays,
    /// Settings from a timer, which the host drops.
    SettingsOnTick,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ChecklistMsg {
    Finish,
    Later,
    Spawn,
    Settings,
    /// List the applications, and dismiss the launcher once the list is in.
    ListThenDismiss,
    Dismiss,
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
            Event::Msg(ChecklistMsg::ListThenDismiss) => Cmd::task("list", async {
                // The dismiss is what counts, whatever the host found.
                crate::launchables::list(crate::launchables::LaunchableKind::Application)
                    .await
                    .ok();
                ChecklistMsg::Dismiss
            }),
            Event::Msg(ChecklistMsg::Dismiss) => Cmd::dismiss(),
            Event::Msg(ChecklistMsg::Extend) => Cmd::extension("from-the-future", Vec::new()),
            Event::Msg(ChecklistMsg::Copy(text)) => {
                crate::clipboard::write(
                    &[crate::clipboard::ClipItem::text(&text)],
                    crate::clipboard::WriteMarks::default(),
                )
                .ok();
                Cmd::dismiss()
            }
            Event::Msg(ChecklistMsg::Show(view)) => {
                Cmd::open_view(torchsnap_gadget_ui::ViewRequest::named(view))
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

    fn view(&self) -> ui::Primitive<ChecklistMsg> {
        let line = |text: &str| ui::Line::sanitized(text);
        let mut children = Vec::new();
        if !self.query.is_empty() {
            children.push(ui::Primitive::from(ui::primitives::ActionableProps {
                key: "current".to_owned(),
                label: line(&self.query),
                actions: ui::Actions::new().primary("Finish", ChecklistMsg::Finish),
                disabled: false,
                query_preview: None,
                child: ui::status_line(line(&self.query)),
            }));
        }
        children.push(ui::status_line(line(&format!("{} done", self.done.len()))));
        if self.mistake == Some(Mistake::TwoOverlays) {
            for _ in 0..2 {
                children.push(ui::Primitive::from(ui::primitives::OverlayProps {
                    label: line("Sure?"),
                    dismiss: None,
                    child: ui::status_line(line("Sure?")),
                }));
            }
        }
        if self.done.is_empty() {
            children.push(ui::empty_state(ui::EmptyState::new(line(
                "Nothing done yet",
            ))));
        } else {
            let rows: Vec<_> = self
                .done
                .iter()
                .map(|task| {
                    ui::list_entry(ui::ListEntry {
                        subtitle: Some(ui::Subtitle::Text(line("finished"))),
                        actions: ui::Actions::new().copy(ChecklistMsg::Copy(task.clone())),
                        ..ui::ListEntry::new(task.as_str(), line(task))
                    })
                })
                .collect();
            children.push(ui::list(ui::List::new("done", line("Done"), rows)));
        }
        ui::Primitive::from(ui::primitives::DivProps {
            children,
            ..ui::primitives::DivProps::default()
        })
    }

    fn subscriptions(&self) -> Vec<Sub<ChecklistMsg>> {
        if self.mistake == Some(Mistake::SettingsOnTick) {
            vec![Sub::every(
                "clock",
                Duration::from_secs(1),
                ChecklistMsg::Tick,
            )]
        } else {
            Vec::new()
        }
    }
}

/// A view of one picture of a stored blob. Each message changes its tree.
struct Album {
    updates: usize,
}

impl View for Album {
    const NAME: &'static str = "album";
    type Context = Tasks;
    type Msg = ChecklistMsg;

    fn open(_tasks: &Tasks, _request: OpenRequest) -> Result<(Self, Cmd<ChecklistMsg>), String> {
        Ok((Album { updates: 0 }, Cmd::none()))
    }

    fn update(&mut self, _tasks: &Tasks, _event: Event<ChecklistMsg>) -> Cmd<ChecklistMsg> {
        self.updates += 1;
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<ChecklistMsg> {
        let picture = ui::Primitive::from(ui::primitives::ImageProps {
            source: ui::primitives::ImageSource::Blob("pic".to_owned()),
            alt: ui::primitives::Alt::Decorative,
            fit: Default::default(),
        });
        let count = ui::status_line(ui::Line::sanitized(&self.updates.to_string()));
        ui::Primitive::from(ui::primitives::DivProps {
            children: vec![picture, count],
            ..Default::default()
        })
    }
}

crate::wire_gadget!(TasksWiring for Tasks, views: [Checklist, Album]);

fn session(query: &str) -> testing::TestSession<Checklist> {
    let tasks = testing::start::<Tasks>().expect("starts");
    testing::open::<Checklist>(&tasks, OpenRequest::new(query)).expect("opens")
}

#[test]
fn query_sends_query_changed() {
    let mut checklist = session("");
    assert_eq!(checklist.stop_keys(), Vec::<String>::new());
    let cmd = checklist.query("water plants");
    assert_eq!(cmd.effects(), []);
    assert_eq!(checklist.stop_keys(), ["current"]);
    assert_eq!(checklist.texts()[0], "water plants");
}

#[test]
fn run_slot_runs_the_stop_action_as_the_user() {
    let mut checklist = session("water plants");
    let _ = checklist.run_slot("current", Slot::Primary);
    assert_eq!(checklist.item_keys(), ["water plants"]);
    assert!(checklist.texts().iter().any(|text| text == "1 done"));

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
fn the_outline_names_each_actionable_by_its_label() {
    let mut checklist = session("");
    assert_eq!(checklist.outline(), Vec::<String>::new());
    let _ = checklist.query("water plants");
    let _ = checklist.run_slot("current", Slot::Primary);
    assert_eq!(
        checklist.outline(),
        [
            "option \"water plants\" 1 of 2",
            "option \"water plants\" 2 of 2"
        ]
    );
    assert_eq!(checklist.item_titles(), ["water plants"]);
}

#[test]
#[should_panic(expected = "the host refuses the tree of the view checklist (DuplicateKey)")]
fn two_rows_under_one_key_are_refused_not_repaired() {
    let mut checklist = session("water plants");
    let _ = checklist.run_slot("current", Slot::Primary);
    let _ = checklist.run_slot("current", Slot::Primary);
}

#[test]
#[should_panic(expected = "the host refuses the tree of the view checklist (MisplacedKind)")]
fn testing_open_validates_every_tree_and_fails_on_a_refusal() {
    let mut checklist = session("");
    let _ = checklist.send(ChecklistMsg::Make(Mistake::TwoOverlays));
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
#[should_panic(expected = "the host drops the dismiss effect of the view checklist")]
fn a_list_the_view_asked_for_finishes_without_a_user_action() {
    let mut checklist = session("");
    let _ = checklist.send(ChecklistMsg::ListThenDismiss);
    let _ = checklist.answer_launchables(0, Ok(Vec::new()));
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
    crate::clipboard::write(
        &[crate::clipboard::ClipItem::text("kept")],
        crate::clipboard::WriteMarks::default(),
    )
    .ok();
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
    assert!(checklist.subscriptions().is_empty());
    let _ = checklist.send(ChecklistMsg::Make(Mistake::SettingsOnTick));
    assert_eq!(checklist.subscriptions().len(), 1);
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

    fn view(&self) -> ui::Primitive<ChecklistMsg> {
        ui::Primitive::from(ui::primitives::DivProps::default())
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

    fn view(&self) -> ui::Primitive<BooksMsg> {
        let rows: Vec<_> = self
            .books
            .iter()
            .map(|book| {
                ui::list_entry(ui::ListEntry {
                    actions: ui::Actions::new().delete(BooksMsg::Delete(book.clone())),
                    ..ui::ListEntry::new(book.as_str(), ui::Line::sanitized(book))
                })
            })
            .collect();
        ui::list(ui::List::new("books", ui::Line::sanitized("Books"), rows))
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

// ---- a view on the settings page ---------------------------------------

fn settings_session(query: &str) -> testing::TestSession<Checklist> {
    let tasks = testing::start::<Tasks>().expect("starts");
    let request = OpenRequest::new(query).with_surface(torchsnap_gadget_ui::Surface::Settings);
    testing::open::<Checklist>(&tasks, request).expect("opens")
}

#[test]
fn a_view_on_the_settings_page_opens_with_a_tree_the_page_can_hold() {
    let _view = settings_session("water plants");
}

#[test]
#[should_panic(expected = "the host drops the open-settings effect of the view checklist")]
fn a_settings_view_may_not_open_the_settings_window_it_stands_in() {
    let mut view = settings_session("");
    let _ = view.send(ChecklistMsg::Settings);
}

#[test]
#[should_panic(expected = "the host drops the open-view effect of the view checklist")]
fn a_settings_view_may_not_open_another_view() {
    let mut view = settings_session("");
    let _ = view.send(ChecklistMsg::Show("checklist".into()));
}

#[test]
#[should_panic(expected = "a virtual list in a settings page's view")]
fn a_settings_view_whose_tree_holds_a_list_is_refused_as_the_host_refuses_it() {
    let mut view = settings_session("water plants");
    // The finished task shows in the list the page has no room for.
    let _ = view.run_slot("current", Slot::Primary);
}

#[test]
fn the_same_tree_passes_in_the_launcher() {
    let mut view = session("water plants");
    let _ = view.run_slot("current", Slot::Primary);
}

#[test]
fn a_picture_of_a_blob_that_is_not_stored_is_warned_about_once() {
    let tasks = testing::start::<Tasks>().expect("starts");
    let mut album = testing::open::<Album>(&tasks, OpenRequest::new("")).expect("opens");
    let _ = album.send(ChecklistMsg::Later);

    let warnings: Vec<String> = testing::Fakes::current()
        .take_logs()
        .into_iter()
        .map(|record| record.message)
        .filter(|message| message.contains("blob"))
        .collect();
    assert_eq!(
        warnings,
        ["Showed the placeholder for a picture: its blob \"pic\" is not stored"]
    );
}

#[test]
fn a_picture_of_a_stored_blob_is_not_warned_about() {
    let tasks = testing::start::<Tasks>().expect("starts");
    let database = crate::sql_storage::connection();
    let transaction = database
        .begin(crate::sql_storage::BeginMode::Immediate)
        .expect("begin");
    transaction
        .put_blob("pic", &crate::blobs::Blob::from_bytes(b"png"))
        .expect("store");
    transaction.commit().expect("commit");

    let _album = testing::open::<Album>(&tasks, OpenRequest::new("")).expect("opens");

    let logs = testing::Fakes::current().take_logs();
    assert!(
        !logs.iter().any(|record| record.message.contains("blob")),
        "{logs:?}"
    );
}
