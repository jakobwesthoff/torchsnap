// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A native view for the tests of `ViewHost` and of the crates that drive
//! one: a list of notes with timers, tasks and settings, and the helpers
//! that open it and read what it did.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, Sub, View, ui};

use super::*;

/// What the notes view shares with its gadget: the notes, and the log of
/// every call the view's code made.
#[derive(Default)]
pub struct Notes {
    pub notes: Mutex<Vec<String>>,
    pub log: Arc<Mutex<Vec<String>>>,
    /// Holds the next `update`: it says it entered on the sender and runs
    /// on once the receiver hears the release.
    held: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    /// The tasks `NotesMsg::Hold` starts, in the order the test planned them.
    plans: Mutex<std::collections::VecDeque<TaskPlan>>,
}

/// A task a test planned: it waits for its gate, answers with `output`, and
/// tells `dropped` when it is dropped, finished or not.
struct TaskPlan {
    gate: tokio::sync::oneshot::Receiver<()>,
    started: std::sync::mpsc::Sender<()>,
    dropped: std::sync::mpsc::Sender<()>,
    output: NotesMsg,
}

/// What a test holds of a planned task.
pub struct PlannedTask {
    /// Lets the task finish.
    pub release: tokio::sync::oneshot::Sender<()>,
    /// Hears the task's first poll.
    pub started: std::sync::mpsc::Receiver<()>,
    /// Hears the task's drop.
    pub dropped: std::sync::mpsc::Receiver<()>,
}

impl Notes {
    pub fn with(notes: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            notes: Mutex::new(notes.iter().map(|note| (*note).to_owned()).collect()),
            log: Arc::default(),
            held: Mutex::default(),
            plans: Mutex::default(),
        })
    }

    /// Plans the task the next `NotesMsg::Hold` starts: it answers with
    /// `output` once released.
    pub fn plan_task(&self, output: NotesMsg) -> PlannedTask {
        let (release, gate) = tokio::sync::oneshot::channel();
        let (started_tx, started) = std::sync::mpsc::channel();
        let (dropped_tx, dropped) = std::sync::mpsc::channel();
        self.plans.lock().unwrap().push_back(TaskPlan {
            gate,
            started: started_tx,
            dropped: dropped_tx,
            output,
        });
        PlannedTask {
            release,
            started,
            dropped,
        }
    }

    /// Holds the view's next `update` until the returned sender releases
    /// it; the returned receiver hears when it entered.
    pub fn hold_next_update(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (entered, has_entered) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        *self.held.lock().unwrap() = Some((entered, released));
        (has_entered, release)
    }

    /// The log so far, emptied.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

/// A list of the notes that contain the query.
pub struct NotesView {
    query: String,
    notes: Vec<String>,
    ticking: bool,
    log: Arc<Mutex<Vec<String>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NotesMsg {
    Add(String),
    /// Reload the notes from the gadget.
    Changed,
    Tick,
    Listen,
    Spawn,
    Panic,
    Dismiss,
    /// Starts the next planned task under this key.
    Hold(String),
    /// Stops the task under this key.
    Stop(String),
    /// Starts a task under this key that panics once released.
    Boom(String),
    /// Starts a `Cmd::run` task under this key whose work fails.
    RunFails(String),
    /// Starts the next planned task under this key as a `Cmd::run` task
    /// that succeeds once released.
    RunHold(String),
    /// Starts the next planned task under this key as a `Cmd::run` task
    /// that panics once released.
    RunBoom(String),
    /// Asks the gadget to run its query again, an effect of gadget scope.
    Rerun,
}

impl NotesView {
    fn note(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

impl View for NotesView {
    const NAME: &'static str = "notes";
    const PREFIX: Option<&'static str> = Some("nn ");
    const RECORD_FRECENCY: bool = true;
    type Context = Notes;
    type Msg = NotesMsg;

    fn open(notes: &Notes, request: OpenRequest) -> Result<(Self, Cmd<NotesMsg>), String> {
        if request.argument.as_deref() == Some("refuse") {
            return Err("cannot open".into());
        }
        let view = NotesView {
            query: request.query.clone(),
            notes: notes.notes.lock().unwrap().clone(),
            ticking: false,
            log: Arc::clone(&notes.log),
        };
        view.note(format!("open:{}", request.query));
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, notes: &Notes, event: Event<NotesMsg>) -> Cmd<NotesMsg> {
        let held = notes.held.lock().unwrap().take();
        if let Some((entered, released)) = held {
            entered.send(()).expect("the test waits for the entry");
            released.recv().expect("the test releases the update");
        }
        self.note(format!("update:{event:?}"));
        match event {
            Event::Query(query) => self.query = query,
            Event::Msg(NotesMsg::Add(note)) => self.notes.push(note),
            Event::Msg(NotesMsg::Changed) => self.notes = notes.notes.lock().unwrap().clone(),
            Event::Msg(NotesMsg::Listen) => self.ticking = true,
            Event::Msg(NotesMsg::Spawn) => return Cmd::task("mine", async { NotesMsg::Tick }),
            Event::Msg(NotesMsg::Hold(key)) => {
                let plan = notes
                    .plans
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("the test planned a task");
                return Cmd::task(key, async move {
                    let _dropped = plan.dropped;
                    torchsnap_base::best_effort::discard(
                        plan.started.send(()),
                        "the test may have stopped listening",
                    );
                    torchsnap_base::best_effort::discard(
                        plan.gate.await,
                        "a dropped gate is a finished task too",
                    );
                    plan.output
                });
            }
            Event::Msg(NotesMsg::Stop(key)) => return Cmd::cancel(key),
            Event::Msg(NotesMsg::Boom(key)) => {
                let plan = notes
                    .plans
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("the test planned a task");
                return Cmd::task(key, async move {
                    torchsnap_base::best_effort::discard(
                        plan.started.send(()),
                        "the test may have stopped listening",
                    );
                    torchsnap_base::best_effort::discard(
                        plan.gate.await,
                        "a dropped gate is a finished task too",
                    );
                    let panics = std::hint::black_box(true);
                    if panics {
                        panic!("a native task panics on purpose");
                    }
                    NotesMsg::Tick
                });
            }
            Event::Msg(NotesMsg::RunFails(key)) => {
                return Cmd::run(key, async { Err("the work failed".to_owned()) });
            }
            Event::Msg(NotesMsg::RunHold(key)) => {
                let plan = notes
                    .plans
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("the test planned a task");
                return Cmd::run(key, async move {
                    let _dropped = plan.dropped;
                    torchsnap_base::best_effort::discard(
                        plan.started.send(()),
                        "the test may have stopped listening",
                    );
                    torchsnap_base::best_effort::discard(
                        plan.gate.await,
                        "a dropped gate is a finished task too",
                    );
                    Ok(())
                });
            }
            Event::Msg(NotesMsg::RunBoom(key)) => {
                let plan = notes
                    .plans
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("the test planned a task");
                return Cmd::run(key, async move {
                    torchsnap_base::best_effort::discard(
                        plan.gate.await,
                        "a dropped gate is a finished task too",
                    );
                    let panics = std::hint::black_box(true);
                    if panics {
                        panic!("a native run task panics on purpose");
                    }
                    Ok(())
                });
            }
            Event::Msg(NotesMsg::Panic) => panic!("the notes view panics on purpose"),
            Event::Msg(NotesMsg::Dismiss) => return Cmd::dismiss(),
            Event::Msg(NotesMsg::Rerun) => return Cmd::rerun_query(),
            _ => {}
        }
        Cmd::none()
    }

    /// The notes that hold the query, in a list keyed `notes`, or the empty
    /// state without one.
    fn view(&self) -> ui::Primitive<NotesMsg> {
        self.note("view".into());
        let rows: Vec<ui::Primitive<NotesMsg>> = self
            .notes
            .iter()
            .filter(|note| note.contains(&self.query))
            .map(|note| {
                ui::list_entry(ui::ListEntry {
                    actions: ui::Actions::new().primary("Add", NotesMsg::Add(note.clone())),
                    ..ui::ListEntry::new(note.as_str(), ui::Line::sanitized(note))
                })
            })
            .collect();
        if rows.is_empty() {
            return ui::empty_state(ui::EmptyState {
                key: "empty".to_owned(),
                icon: None,
                title: ui::Line::sanitized("No notes"),
                description: None,
                actions: ui::Actions::new(),
            });
        }
        ui::list(
            "notes",
            ui::Line::sanitized("Notes"),
            ui::EntrySize::Single,
            rows,
            Vec::new(),
        )
    }

    fn subscriptions(&self) -> Sub<NotesMsg> {
        if self.ticking {
            Sub::batch([
                Sub::every("tick", Duration::from_millis(250), NotesMsg::Tick),
                Sub::selection(),
                Sub::setting("theme"),
            ])
        } else {
            Sub::none()
        }
    }

    fn close(self, _notes: &Notes) {
        self.note("close".into());
        if self.query == "panic-close" {
            panic!("the notes view panics in its close on purpose");
        }
    }
}

pub fn request(view: &str, query: &str) -> OpenView {
    OpenView {
        view: view.into(),
        argument: None,
        query: query.into(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

/// The host state of a call after a refused tree.
pub fn resend() -> HostView {
    HostView {
        resend: true,
        ..HostView::default()
    }
}

pub fn action(message: &NotesMsg) -> UiEvent {
    UiEvent::Action(serde_json::to_string(message).expect("encodes"))
}
