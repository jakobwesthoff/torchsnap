// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use crate::ExtensionArg;
use torchsnap_ui_kit::Key;

/// A type with no values. `Cmd<Never>` is a command whose tasks deliver no
/// message, which is all an entry point without a message loop can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Never {}

// A gadget's message type travels as JSON in its actions, so a gadget
// whose rows run nothing (`type Msg = Never`) needs these too. No value
// is ever written, and no JSON reads as one.
impl serde::Serialize for Never {
    fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
        match *self {}
    }
}

impl<'de> serde::Deserialize<'de> for Never {
    fn deserialize<D: serde::Deserializer<'de>>(_deserializer: D) -> Result<Self, D::Error> {
        Err(serde::de::Error::custom("a `Never` message has no value"))
    }
}

/// A request to open one of the calling gadget's own views.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ViewRequest {
    pub view: String,
    pub argument: Option<String>,
    pub query: Option<String>,
}

impl ViewRequest {
    /// A request by view name. Gadget code names a view through its type
    /// with [`ViewRequest::new`]; this constructor is for the host, which
    /// decodes a request by name from the wire.
    #[doc(hidden)]
    pub fn named(view: impl Into<String>) -> Self {
        Self {
            view: view.into(),
            argument: None,
            query: None,
        }
    }

    /// Free text the view receives when it opens, such as an item id.
    pub fn argument(mut self, argument: impl Into<String>) -> Self {
        self.argument = Some(argument.into());
        self
    }

    /// The query the launcher opens with.
    pub fn query(mut self, query: impl Into<String>) -> Self {
        self.query = Some(query.into());
        self
    }
}

/// Where a `select` moves a view's selection: to the actionable or row
/// keyed `key` in the stop (a tabgroup, list or grid) at `stop_key_path`.
/// Keys are unique only among siblings, so without a key path the host
/// selects in the first stop in tree order that holds the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectTarget {
    /// The stop's key path: the keys of its keyed ancestors and its own,
    /// joined by `/`.
    pub stop_key_path: Option<String>,
    pub key: Key,
}

impl SelectTarget {
    /// `key` in the stop at `stop_key_path`.
    pub fn in_stop(stop_key_path: impl Into<String>, key: impl Into<Key>) -> Self {
        Self {
            stop_key_path: Some(stop_key_path.into()),
            key: key.into(),
        }
    }
}

// A bare key selects in the first stop that holds it.
impl From<Key> for SelectTarget {
    fn from(key: Key) -> Self {
        Self {
            stop_key_path: None,
            key,
        }
    }
}

impl From<&str> for SelectTarget {
    fn from(key: &str) -> Self {
        Self::from(key.to_owned())
    }
}

/// A request to the host about the gadget's own UI.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Dismiss,
    CloseView,
    OpenView(ViewRequest),
    OpenSettings,
    /// What the call was for did not work, for the reason in the text. See
    /// [`Cmd::fail`].
    Fail(String),
    SetQuery(String),
    Select(SelectTarget),
    /// Gadget scope: ask the gadget's `query` again for the query on screen.
    RerunQuery,
    /// Gadget scope: a failure after `enable`, shown on the gadget's card
    /// in Settings until the gadget clears it.
    ReportProblem(String),
    /// Gadget scope: remove the problem the gadget reported, once it is
    /// solved.
    ClearProblem,
    /// A kind the typed cases do not cover.
    Extension {
        kind: String,
        args: Vec<ExtensionArg>,
    },
}

impl Effect {
    /// The case's kebab-case name, for the console records that say an
    /// effect was dropped.
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Dismiss => "dismiss",
            Effect::CloseView => "close-view",
            Effect::OpenView(_) => "open-view",
            Effect::OpenSettings => "open-settings",
            Effect::Fail(_) => "fail",
            Effect::SetQuery(_) => "set-query",
            Effect::Select(_) => "select",
            Effect::RerunQuery => "rerun-query",
            Effect::ReportProblem(_) => "report-problem",
            Effect::ClearProblem => "clear-problem",
            Effect::Extension { .. } => "extension",
        }
    }
}

/// Where a call into a gadget comes from, which decides the effects it may
/// ask for. The host asks [`Effect::allowed_from`] for the effects of every
/// answer, per call. The SDK asks it on the guest side too, per event,
/// as one answer can hold the effects of several events, which the host
/// can't tell apart. The host still asks again, as it can't trust a guest.
///
/// The origins at gadget scope are the entry points of the gadget itself.
/// The view origins are the calls of an open view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallOrigin {
    /// A search. It answers with rows, so no effect counts.
    Search,
    /// A call nobody waits for: the start, a setting change, a timer
    /// tick, or a task message the host cannot have tied to
    /// a user event.
    Background,
    /// A task message that may descend from a user event that is still
    /// recent. The host honours `dismiss` and `fail` when it does
    /// and drops them otherwise; the guest cannot tell, so it lets them
    /// through.
    StampedTask,
    /// The user ran an action of a result.
    ResultAction,
    /// The user pressed a global shortcut. No launcher is open to show a
    /// message, so the host records it as the shortcut's failure.
    Shortcut,
    /// The user ran an action of the gadget's settings page. The user is
    /// in Settings already, so opening it does nothing, and the page shows
    /// a message under the item.
    SettingsAction,
    /// A view call that answers what the user typed or ran: its open, or
    /// an update with a user event of that kind.
    ViewAnswering,
    /// A view call with a user event that is no answer to typed or run
    /// input, such as a selection change or the answer to a request a
    /// user event started. Opening Settings needs an answer to input.
    ViewUserEvent,
    /// A view update without a user event: a timer, a notification or a
    /// setting change.
    ViewUnstampedUpdate,
    /// A view's rebuild after the stack went back to it, or its open
    /// without the user's stamp.
    ViewMessageOnly,
}

impl Effect {
    /// Whether the effect concerns the gadget as a whole and not the UI its
    /// call came from. The host carries these out itself.
    pub fn is_gadget_wide(&self) -> bool {
        matches!(
            self,
            Effect::RerunQuery | Effect::ReportProblem(_) | Effect::ClearProblem
        )
    }

    /// Whether a call from `origin` may ask for this effect. This is the
    /// one table of the matrix: whoever takes the effects of a call maps the
    /// call to a [`CallOrigin`] and asks here.
    ///
    /// The gadget-wide effects pass from every call but a search. An
    /// [`Effect::Extension`] never does: the host does not know it. A case
    /// added later is dropped until this table names it.
    pub fn allowed_from(&self, origin: CallOrigin) -> bool {
        let gadget_wide = self.is_gadget_wide();
        let message = matches!(self, Effect::Fail(_));
        // What a user event in a view may ask of the view's own UI, bar
        // opening Settings and the message every view call may show.
        let view_ui = matches!(
            self,
            Effect::Dismiss
                | Effect::CloseView
                | Effect::OpenView(_)
                | Effect::SetQuery(_)
                | Effect::Select(_)
        );
        let open_settings = matches!(self, Effect::OpenSettings);
        match origin {
            CallOrigin::Search => false,
            CallOrigin::Background => gadget_wide,
            CallOrigin::StampedTask => gadget_wide || message || matches!(self, Effect::Dismiss),
            CallOrigin::ResultAction => {
                gadget_wide
                    || message
                    || open_settings
                    || matches!(self, Effect::Dismiss | Effect::OpenView(_))
            }
            CallOrigin::Shortcut => {
                gadget_wide || message || open_settings || matches!(self, Effect::OpenView(_))
            }
            CallOrigin::SettingsAction => gadget_wide || message || open_settings,
            CallOrigin::ViewAnswering => gadget_wide || message || open_settings || view_ui,
            CallOrigin::ViewUserEvent => gadget_wide || message || view_ui,
            CallOrigin::ViewUnstampedUpdate => {
                gadget_wide || message || matches!(self, Effect::CloseView)
            }
            CallOrigin::ViewMessageOnly => gadget_wide || message,
        }
    }
}

/// Work a task runs. A component has one thread and its executor never
/// moves a future, so the futures need not be `Send`.
type Work<T> = Pin<Box<dyn Future<Output = T>>>;

/// What a started task does when it finishes.
pub enum TaskWork<M> {
    /// The output becomes a message for the owner's `update`.
    Message(Work<M>),
    /// No message: an `Err` is a warn record naming the task's key.
    Run(Work<Result<(), String>>),
    /// Stop the running task under the key; starts nothing.
    Cancel,
}

/// The kind of a [`TaskWork`], which is all a test can compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Message,
    Run,
    Cancel,
}

/// One task a [`Cmd`] starts or cancels, under its key.
#[non_exhaustive]
pub struct TaskSpec<M> {
    pub key: String,
    pub work: TaskWork<M>,
}

impl<M> TaskSpec<M> {
    pub fn kind(&self) -> TaskKind {
        match self.work {
            TaskWork::Message(_) => TaskKind::Message,
            TaskWork::Run(_) => TaskKind::Run,
            TaskWork::Cancel => TaskKind::Cancel,
        }
    }
}

/// What gadget code asks the host to do, and the tasks it starts. A
/// value, so tests assert on it.
#[must_use]
pub struct Cmd<M> {
    effects: Vec<Effect>,
    tasks: Vec<TaskSpec<M>>,
}

impl<M> Cmd<M> {
    fn of(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            tasks: Vec::new(),
        }
    }

    fn of_task(key: String, work: TaskWork<M>) -> Self {
        Self {
            effects: Vec::new(),
            tasks: vec![TaskSpec { key, work }],
        }
    }

    pub fn none() -> Self {
        Self::of(Vec::new())
    }

    /// A command that only carries `effects`.
    pub fn from_effects(effects: Vec<Effect>) -> Self {
        Self::of(effects)
    }

    /// All the commands, their effects in order. A task replaces an earlier one of the batch under the same
    /// key, as it would replace a running one.
    pub fn batch(commands: impl IntoIterator<Item = Cmd<M>>) -> Self {
        let mut batch = Self::none();
        for command in commands {
            batch.effects.extend(command.effects);
            for task in command.tasks {
                batch.tasks.retain(|earlier| earlier.key != task.key);
                batch.tasks.push(task);
            }
        }
        batch
    }

    pub fn dismiss() -> Self {
        Self::of(vec![Effect::Dismiss])
    }

    pub fn close_view() -> Self {
        Self::of(vec![Effect::CloseView])
    }

    pub fn open_view(request: ViewRequest) -> Self {
        Self::of(vec![Effect::OpenView(request)])
    }

    pub fn open_settings() -> Self {
        Self::of(vec![Effect::OpenSettings])
    }

    /// Says that what the call was for did not work, and why. `text` is a
    /// sentence without a full stop, such as "Could not change the network:
    /// no ZeroTier token is configured". The host shows it as an error:
    ///
    /// - Of an action of a result it stands in the launcher's footer,
    ///   behind the title of the result.
    /// - Of a settings action it stands under the action's item.
    /// - Of a shortcut it goes to the log alone, as no launcher is open.
    /// - Of a view it stands in the launcher's footer, behind the gadget's
    ///   name, or under the item of the settings page that shows the view.
    /// - Of a task it stands in the footer, behind the gadget's name, while
    ///   the user action that started the task is recent.
    ///
    /// The failure of an action, a settings action and a shortcut also goes
    /// to the log. In place of a blank text the host shows "The gadget did not
    /// say what went wrong". A call that worked answers without this command.
    pub fn fail(text: impl Into<String>) -> Self {
        Self::of(vec![Effect::Fail(text.into())])
    }

    pub fn set_query(text: impl Into<String>) -> Self {
        Self::of(vec![Effect::SetQuery(text.into())])
    }

    /// Select `key` in the first stop in tree order that holds it.
    pub fn select(key: impl Into<Key>) -> Self {
        Self::of(vec![Effect::Select(SelectTarget::from(key.into()))])
    }

    /// Select `key` in the stop at `stop_key_path`, for a key that more
    /// than one stop holds.
    pub fn select_in(stop_key_path: impl Into<String>, key: impl Into<Key>) -> Self {
        Self::of(vec![Effect::Select(SelectTarget::in_stop(
            stop_key_path,
            key,
        ))])
    }

    /// Gadget scope: ask the gadget's `query` again for the query on
    /// screen. A new catalog needs no such ask, as the host matches it by
    /// itself.
    pub fn rerun_query() -> Self {
        Self::of(vec![Effect::RerunQuery])
    }

    /// Gadget scope: a failure after `start`, worded as for [`Cmd::fail`]
    /// and shown on the gadget's card in Settings until
    /// [`Cmd::clear_problem`], a turn-off, a crash or a restart removes it.
    pub fn report_problem(text: impl Into<String>) -> Self {
        Self::of(vec![Effect::ReportProblem(text.into())])
    }

    /// Gadget scope: remove the problem [`Cmd::report_problem`] reported,
    /// once it is solved. Nothing happens when none is shown.
    pub fn clear_problem() -> Self {
        Self::of(vec![Effect::ClearProblem])
    }

    /// An effect of a kind the typed cases do not cover. A host that does
    /// not know `kind` drops this effect alone and keeps the others of the
    /// answer.
    pub fn extension(kind: impl Into<String>, args: Vec<ExtensionArg>) -> Self {
        Self::of(vec![Effect::Extension {
            kind: kind.into(),
            args,
        }])
    }

    /// Run `work` for its owner and deliver its output as a message, at
    /// the completion's place among the owner's events. A task under a key
    /// that is still running is dropped and replaced; a dropped task never
    /// delivers and its requests are cancelled. `work` owns what it needs
    /// and cannot borrow the model.
    ///
    /// It need not be `Send`, as a component runs its tasks on one thread:
    ///
    /// ```
    /// use torchsnap_gadget_ui::Cmd;
    ///
    /// let shared = std::rc::Rc::new(1);
    /// let _: Cmd<()> = Cmd::task("key", async move {
    ///     std::future::ready(()).await;
    ///     let _ = &shared;
    /// });
    /// ```
    pub fn task(key: impl Into<String>, work: impl Future<Output = M> + 'static) -> Self {
        Self::of_task(key.into(), TaskWork::Message(Box::pin(work)))
    }

    /// Run `work` without a message, for work whose result lands in a
    /// capability such as rows stored in SQL. It changes no model and
    /// returns no effects; an `Err` is a warn record naming `key`. Keys and
    /// replacement as for [`Cmd::task`].
    pub fn run(
        key: impl Into<String>,
        work: impl Future<Output = Result<(), String>> + 'static,
    ) -> Self {
        Self::of_task(key.into(), TaskWork::Run(Box::pin(work)))
    }

    /// Stop the running task under `key`. Nothing happens when none runs.
    pub fn cancel(key: impl Into<String>) -> Self {
        Self::of_task(key.into(), TaskWork::Cancel)
    }

    /// The effects, in the order they were asked for.
    pub fn effects(&self) -> Vec<Effect> {
        self.effects.clone()
    }

    /// The keys of the tasks started or cancelled, in order.
    pub fn task_keys(&self) -> impl Iterator<Item = &str> {
        self.tasks.iter().map(|task| task.key.as_str())
    }

    /// The effects without the tasks. A caller that cannot run tasks drops
    /// them here, so it checks [`Cmd::task_keys`] first.
    pub fn into_effects(self) -> Vec<Effect> {
        self.effects
    }

    /// Take the tasks out, leaving the effects. A caller that runs tasks
    /// takes them first and passes the rest on.
    pub fn take_tasks(&mut self) -> Vec<TaskSpec<M>> {
        std::mem::take(&mut self.tasks)
    }

    /// Keep only the effects `keep` accepts. The tasks stay.
    pub fn retain_effects(mut self, keep: impl FnMut(&Effect) -> bool) -> Self {
        self.effects.retain(keep);
        self
    }

    /// The effects and the tasks, in the order they were asked for.
    pub fn into_parts(self) -> (Vec<Effect>, Vec<TaskSpec<M>>) {
        (self.effects, self.tasks)
    }
}

// Written by hand: derives would demand `M: Debug` and `M: PartialEq`
// although `M` is only the output of futures, which neither can see.
impl<M> Default for Cmd<M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<M> fmt::Debug for Cmd<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tasks: Vec<String> = self
            .tasks
            .iter()
            .map(|task| format!("{:?}:{}", task.kind(), task.key))
            .collect();
        f.debug_struct("Cmd")
            .field("effects", &self.effects)
            .field("tasks", &tasks)
            .finish()
    }
}

/// Futures cannot be compared, so two commands are equal when their
/// effects are and they start or cancel the same keys by the same kind.
impl<M> PartialEq for Cmd<M> {
    fn eq(&self, other: &Self) -> bool {
        self.effects == other.effects
            && self.tasks.len() == other.tasks.len()
            && self
                .tasks
                .iter()
                .zip(&other.tasks)
                .all(|(a, b)| a.key == b.key && a.kind() == b.kind())
    }
}

#[cfg(test)]
#[path = "cmd_tests.rs"]
mod tests;
