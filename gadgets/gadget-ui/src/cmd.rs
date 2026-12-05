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
    /// decodes a request by name from the wire, and for native gadgets,
    /// whose views have no [`View`](crate::View) type yet.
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
#[non_exhaustive]
pub enum Effect {
    Dismiss,
    CloseView,
    OpenView(ViewRequest),
    OpenSettings,
    ShowMessage(String),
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
    /// The kind of an extension a host that does not know it must refuse
    /// along with the command it is in: an extension whose args do not hold
    /// `optional` as a flag set to true. `None` for every other effect and
    /// for an optional extension, which a host may drop on its own.
    pub fn required_extension(&self) -> Option<&str> {
        let Effect::Extension { kind, args } = self else {
            return None;
        };
        let optional = args.iter().any(|arg| {
            arg.name == "optional" && matches!(arg.value, crate::ExtensionValue::Flag(true))
        });
        (!optional).then_some(kind.as_str())
    }

    /// The case's kebab-case name, for the console records that say an
    /// effect was dropped.
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Dismiss => "dismiss",
            Effect::CloseView => "close-view",
            Effect::OpenView(_) => "open-view",
            Effect::OpenSettings => "open-settings",
            Effect::ShowMessage(_) => "show-message",
            Effect::SetQuery(_) => "set-query",
            Effect::Select(_) => "select",
            Effect::RerunQuery => "rerun-query",
            Effect::ReportProblem(_) => "report-problem",
            Effect::ClearProblem => "clear-problem",
            Effect::Extension { .. } => "extension",
        }
    }
}

/// What stands behind a call into a gadget, and so which of its effects
/// mean something. The host judges the effects of every answer by this,
/// and the SDK applies the same table on the guest side to tell an author
/// when the host would drop an effect. The guest cannot be trusted to
/// apply it, so the host judges again.
///
/// The gadget-scope standings are the entry points of the gadget itself.
/// The view standings are the calls of an open view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// A search. It answers with rows, so no effect counts.
    Search,
    /// A call nobody waits for: the start, a setting change, a scheduled
    /// task, a timer tick, or a task message the host cannot have tied to
    /// a user event.
    Background,
    /// A task message that may descend from a user event that is still
    /// recent. The host honours `dismiss` and `show-message` when it does
    /// and drops them otherwise; the guest cannot tell, so it lets them
    /// through.
    StampedTask,
    /// The user ran an action of a result.
    ResultAction,
    /// The user pressed a global shortcut.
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
    /// Whether the host acts on this effect in a call of the given
    /// standing. This is the one table of the matrix; every judge maps its
    /// own call kind to a [`Standing`] and asks it.
    ///
    /// The effects that concern the gadget as a whole (`rerun-query`,
    /// `report-problem`, `clear-problem`) pass from every call but a
    /// search. An [`Effect::Extension`] never does: the host does not know
    /// it. A case added later is dropped until this table names it.
    pub fn honoured_in(&self, standing: Standing) -> bool {
        let gadget_wide = matches!(
            self,
            Effect::RerunQuery | Effect::ReportProblem(_) | Effect::ClearProblem
        );
        let message = matches!(self, Effect::ShowMessage(_));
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
        match standing {
            Standing::Search => false,
            Standing::Background => gadget_wide,
            Standing::StampedTask => gadget_wide || message || matches!(self, Effect::Dismiss),
            Standing::ResultAction => {
                gadget_wide
                    || message
                    || open_settings
                    || matches!(self, Effect::Dismiss | Effect::OpenView(_))
            }
            Standing::Shortcut => {
                gadget_wide || open_settings || matches!(self, Effect::OpenView(_))
            }
            Standing::SettingsAction => gadget_wide || message || open_settings,
            Standing::ViewAnswering => gadget_wide || message || open_settings || view_ui,
            Standing::ViewUserEvent => gadget_wide || message || view_ui,
            Standing::ViewUnstampedUpdate => {
                gadget_wide || message || matches!(self, Effect::CloseView)
            }
            Standing::ViewMessageOnly => gadget_wide || message,
        }
    }
}

/// Work a task runs. A WASM component has one thread and its executor
/// never moves a future, so the futures need not be `Send`. With the
/// `send-tasks` feature, which only the host's own crates turn on, they
/// are: a native view's task runs on the host's runtime.
#[cfg(not(feature = "send-tasks"))]
type Work<T> = Pin<Box<dyn Future<Output = T>>>;
#[cfg(feature = "send-tasks")]
type Work<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// `Send` under the `send-tasks` feature and nothing without it, so the
/// signature of [`Cmd::task`] asks of a future what the crate that runs it
/// needs.
#[cfg(feature = "send-tasks")]
pub trait MaybeSend: Send {}
#[cfg(feature = "send-tasks")]
impl<T: Send> MaybeSend for T {}

/// `Send` under the `send-tasks` feature and nothing without it.
#[cfg(not(feature = "send-tasks"))]
pub trait MaybeSend {}
#[cfg(not(feature = "send-tasks"))]
impl<T> MaybeSend for T {}

/// What a task's future may hold across an await depends on the feature. A
/// native view's task must be `Send`; a WASM view's need not be.
///
#[cfg_attr(
    feature = "send-tasks",
    doc = "```compile_fail\n// A future that holds an `Rc` across an await is not `Send`.\nuse torchsnap_gadget_ui::Cmd;\nlet shared = std::rc::Rc::new(1);\nlet _: Cmd<()> = Cmd::task(\"key\", async move {\n    std::future::ready(()).await;\n    let _ = &shared;\n});\n```"
)]
#[cfg_attr(
    not(feature = "send-tasks"),
    doc = "```\n// Without the feature the same future is accepted.\nuse torchsnap_gadget_ui::Cmd;\nlet shared = std::rc::Rc::new(1);\nlet _: Cmd<()> = Cmd::task(\"key\", async move {\n    std::future::ready(()).await;\n    let _ = &shared;\n});\n```"
)]
#[allow(dead_code)]
struct TaskBounds;

/// What a started task does when it finishes.
#[non_exhaustive]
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
#[non_exhaustive]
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
    /// One group per command that was put together: the host judges a
    /// group as a whole, so an effect it cannot honour takes down only the
    /// command it belongs to.
    effects: Vec<Vec<Effect>>,
    tasks: Vec<TaskSpec<M>>,
}

impl<M> Cmd<M> {
    fn of(effects: Vec<Effect>) -> Self {
        Self {
            effects: if effects.is_empty() {
                Vec::new()
            } else {
                vec![effects]
            },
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

    /// A command that only carries `effects`, all of them as one group.
    pub fn from_effects(effects: Vec<Effect>) -> Self {
        Self::of(effects)
    }

    /// A command that only carries the groups `groups`, each kept as the
    /// command it was. Empty groups are dropped.
    pub fn from_groups(groups: Vec<Vec<Effect>>) -> Self {
        Self {
            effects: groups
                .into_iter()
                .filter(|group| !group.is_empty())
                .collect(),
            tasks: Vec::new(),
        }
    }

    /// All the commands, in order, each with its effects as a group of its
    /// own. A task replaces an earlier one of the batch under the same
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

    pub fn show_message(text: impl Into<String>) -> Self {
        Self::of(vec![Effect::ShowMessage(text.into())])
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
    /// screen. The host does not match the gadget's catalog again: a new
    /// catalog shows from the next keystroke.
    pub fn rerun_query() -> Self {
        Self::of(vec![Effect::RerunQuery])
    }

    /// Gadget scope: a failure after `start`, shown on the gadget's card
    /// in Settings until [`Cmd::clear_problem`], a turn-off, a crash or
    /// a restart removes it.
    pub fn report_problem(text: impl Into<String>) -> Self {
        Self::of(vec![Effect::ReportProblem(text.into())])
    }

    /// Gadget scope: remove the problem [`Cmd::report_problem`] reported,
    /// once it is solved. Nothing happens when none is shown.
    pub fn clear_problem() -> Self {
        Self::of(vec![Effect::ClearProblem])
    }

    /// An effect of a kind the typed cases do not cover. A host that does
    /// not know `kind` drops this whole command, and with it every effect
    /// batched into it, unless `args` holds `optional` as a flag set to
    /// true: then only the extension goes.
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
    pub fn task(
        key: impl Into<String>,
        work: impl Future<Output = M> + MaybeSend + 'static,
    ) -> Self {
        Self::of_task(key.into(), TaskWork::Message(Box::pin(work)))
    }

    /// Run `work` without a message, for work whose result lands in a
    /// capability such as rows stored in SQL. It changes no model and
    /// returns no effects; an `Err` is a warn record naming `key`. Keys and
    /// replacement as for [`Cmd::task`].
    pub fn run(
        key: impl Into<String>,
        work: impl Future<Output = Result<(), String>> + MaybeSend + 'static,
    ) -> Self {
        Self::of_task(key.into(), TaskWork::Run(Box::pin(work)))
    }

    /// Stop the running task under `key`. Nothing happens when none runs.
    pub fn cancel(key: impl Into<String>) -> Self {
        Self::of_task(key.into(), TaskWork::Cancel)
    }

    /// The effects of every group, in the order they were asked for.
    pub fn effects(&self) -> Vec<Effect> {
        self.effects.iter().flatten().cloned().collect()
    }

    /// The effects as the groups the host judges, one per command.
    pub fn effect_groups(&self) -> &[Vec<Effect>] {
        &self.effects
    }

    /// The keys of the tasks started or cancelled, in order.
    pub fn task_keys(&self) -> impl Iterator<Item = &str> {
        self.tasks.iter().map(|task| task.key.as_str())
    }

    /// Keep only the commands (effect groups) `keep` accepts. The tasks stay.
    pub fn retain_commands(mut self, mut keep: impl FnMut(&[Effect]) -> bool) -> Self {
        self.effects.retain(|command| keep(command));
        self
    }

    /// The effect groups without the tasks. A caller that cannot run tasks
    /// drops them here, so it checks [`Cmd::task_keys`] first.
    pub fn into_effects(self) -> Vec<Vec<Effect>> {
        self.effects
    }

    /// Take the tasks out, leaving the effects. A caller that runs tasks
    /// takes them first and passes the rest on.
    pub fn take_tasks(&mut self) -> Vec<TaskSpec<M>> {
        std::mem::take(&mut self.tasks)
    }

    /// Keep only the effects `keep` accepts. A group that loses all its
    /// effects goes. The tasks stay.
    pub fn retain_effects(mut self, mut keep: impl FnMut(&Effect) -> bool) -> Self {
        for group in &mut self.effects {
            group.retain(&mut keep);
        }
        self.effects.retain(|group| !group.is_empty());
        self
    }

    /// The effect groups and the tasks, in the order they were asked for.
    pub fn into_parts(self) -> (Vec<Vec<Effect>>, Vec<TaskSpec<M>>) {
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
