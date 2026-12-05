// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use crate::Prop;
use crate::ui::Key;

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
    Select(Key),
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
        args: Vec<Prop>,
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
        let optional = args
            .iter()
            .any(|arg| arg.name == "optional" && matches!(arg.value, crate::Value::Flag(true)));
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

    pub fn select(key: impl Into<Key>) -> Self {
        Self::of(vec![Effect::Select(key.into())])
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
    pub fn extension(kind: impl Into<String>, args: Vec<Prop>) -> Self {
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
mod tests {
    use super::*;
    use crate::Value;

    #[test]
    fn every_effect_has_a_kebab_case_name_for_logs() {
        let cases = [
            (Effect::Dismiss, "dismiss"),
            (Effect::CloseView, "close-view"),
            (Effect::OpenView(ViewRequest::named("v")), "open-view"),
            (Effect::OpenSettings, "open-settings"),
            (Effect::ShowMessage("m".into()), "show-message"),
            (Effect::SetQuery("q".into()), "set-query"),
            (Effect::Select("k".into()), "select"),
            (Effect::RerunQuery, "rerun-query"),
            (Effect::ReportProblem("p".into()), "report-problem"),
            (Effect::ClearProblem, "clear-problem"),
            (
                Effect::Extension {
                    kind: "k".into(),
                    args: Vec::new(),
                },
                "extension",
            ),
        ];
        for (effect, name) in cases {
            assert_eq!(effect.name(), name);
        }
    }

    #[test]
    fn none_has_no_effects() {
        assert_eq!(Cmd::<Never>::none().effects(), []);
        assert_eq!(Cmd::<Never>::default(), Cmd::none());
    }

    #[test]
    fn each_constructor_yields_its_effect() {
        let request = ViewRequest::named("history").argument("7").query("abc");
        let cases: Vec<(Cmd<Never>, Effect)> = vec![
            (Cmd::dismiss(), Effect::Dismiss),
            (Cmd::close_view(), Effect::CloseView),
            (Cmd::open_view(request.clone()), Effect::OpenView(request)),
            (Cmd::open_settings(), Effect::OpenSettings),
            (Cmd::show_message("hi"), Effect::ShowMessage("hi".into())),
            (Cmd::set_query("q"), Effect::SetQuery("q".into())),
            (Cmd::select("row-1"), Effect::Select("row-1".into())),
            (Cmd::rerun_query(), Effect::RerunQuery),
            (
                Cmd::report_problem("daemon gone"),
                Effect::ReportProblem("daemon gone".into()),
            ),
            (Cmd::clear_problem(), Effect::ClearProblem),
            (
                Cmd::extension("later", vec![Prop::new("n", Value::Int(3))]),
                Effect::Extension {
                    kind: "later".into(),
                    args: vec![Prop::new("n", Value::Int(3))],
                },
            ),
        ];
        for (cmd, effect) in cases {
            assert_eq!(cmd.effects(), std::slice::from_ref(&effect), "{effect:?}");
            assert_eq!(cmd.effect_groups(), [vec![effect.clone()]]);
            assert_eq!(cmd.into_effects(), vec![vec![effect]]);
        }
    }

    #[test]
    fn batch_keeps_the_order_of_its_commands() {
        let cmd = Cmd::<Never>::batch([Cmd::show_message("a"), Cmd::none(), Cmd::dismiss()]);
        assert_eq!(
            cmd.effects(),
            [Effect::ShowMessage("a".into()), Effect::Dismiss]
        );
    }

    #[test]
    fn a_view_request_starts_without_argument_and_query() {
        let request = ViewRequest::named("history");
        assert_eq!(request.view, "history");
        assert_eq!(request.argument, None);
        assert_eq!(request.query, None);
        let request = request.argument("7").query("abc");
        assert_eq!(request.argument.as_deref(), Some("7"));
        assert_eq!(request.query.as_deref(), Some("abc"));
    }

    #[test]
    fn a_command_needs_nothing_of_its_message_type() {
        struct NoTraits;
        let cmd: Cmd<NoTraits> = Cmd::dismiss();
        assert_eq!(cmd, Cmd::dismiss());
        assert!(format!("{cmd:?}").contains("Dismiss"));
    }

    /// Runs a future that needs no wake-up to its output.
    fn ready<T>(work: Pin<Box<dyn Future<Output = T>>>) -> T {
        let mut work = work;
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match work.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => panic!("the future was not ready"),
        }
    }

    #[test]
    fn a_task_names_its_key_and_carries_no_effect() {
        let cmd = Cmd::task("poll", async { 7_u32 });

        assert_eq!(cmd.effects(), []);
        assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["poll"]);
        let (effects, tasks) = cmd.into_parts();
        assert!(effects.is_empty());
        let [spec] = <[TaskSpec<u32>; 1]>::try_from(tasks)
            .ok()
            .expect("one task");
        assert_eq!(spec.kind(), TaskKind::Message);
        let TaskWork::Message(work) = spec.work else {
            panic!("a message task");
        };
        assert_eq!(ready(work), 7);
    }

    #[test]
    fn a_run_task_has_no_message_and_reports_its_result() {
        let cmd = Cmd::<Never>::run("refresh", async { Err("offline".to_owned()) });

        assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["refresh"]);
        let (_, mut tasks) = cmd.into_parts();
        let spec = tasks.pop().expect("one task");
        assert_eq!(spec.kind(), TaskKind::Run);
        let TaskWork::Run(work) = spec.work else {
            panic!("a run task");
        };
        assert_eq!(ready(work), Err("offline".to_owned()));
    }

    #[test]
    fn cancel_names_a_key_and_starts_nothing() {
        let cmd = Cmd::<Never>::cancel("poll");

        let (effects, tasks) = cmd.into_parts();
        assert!(effects.is_empty());
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].key, "poll");
        assert_eq!(tasks[0].kind(), TaskKind::Cancel);
    }

    fn ext(args: Vec<Prop>) -> Effect {
        Effect::Extension {
            kind: "later".into(),
            args,
        }
    }

    #[test]
    fn an_extension_is_required_unless_it_is_marked_optional() {
        let optional = |flag| vec![Prop::new("optional", Value::Flag(flag))];
        assert_eq!(ext(Vec::new()).required_extension(), Some("later"));
        assert_eq!(ext(optional(false)).required_extension(), Some("later"));
        assert_eq!(ext(optional(true)).required_extension(), None);
        // The mark is a flag: the text "true" does not count.
        let text = vec![Prop::new("optional", Value::Text("true".into()))];
        assert_eq!(ext(text).required_extension(), Some("later"));
        // Other arguments do not mark it.
        let other = vec![Prop::new("n", Value::Int(1))];
        assert_eq!(ext(other).required_extension(), Some("later"));
        assert_eq!(Effect::Dismiss.required_extension(), None);
        assert_eq!(Effect::ShowMessage("m".into()).required_extension(), None);
    }

    #[test]
    fn retain_commands_keeps_the_commands_the_test_accepts_and_the_tasks() {
        let cmd = Cmd::<u8>::batch([
            Cmd::from_effects(vec![Effect::Dismiss, ext(Vec::new())]),
            Cmd::show_message("kept"),
            Cmd::task("k", async { 1_u8 }),
        ])
        .retain_commands(|command| command.iter().all(|e| e.required_extension().is_none()));
        assert_eq!(
            cmd.effect_groups(),
            [vec![Effect::ShowMessage("kept".into())]]
        );
        assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["k"]);
    }

    #[test]
    fn a_batch_keeps_its_commands_apart() {
        let cmd = Cmd::<Never>::batch([
            Cmd::from_effects(vec![Effect::Dismiss, Effect::RerunQuery]),
            Cmd::none(),
            Cmd::show_message("a"),
        ]);
        assert_eq!(
            cmd.effect_groups(),
            [
                vec![Effect::Dismiss, Effect::RerunQuery],
                vec![Effect::ShowMessage("a".into())],
            ]
        );
    }

    #[test]
    fn a_batch_of_batches_keeps_every_command_apart() {
        let inner = Cmd::<Never>::batch([Cmd::dismiss(), Cmd::rerun_query()]);
        let cmd = Cmd::batch([inner, Cmd::show_message("a")]);
        assert_eq!(cmd.effect_groups().len(), 3);
    }

    #[test]
    fn a_command_that_asks_for_nothing_has_no_group() {
        assert!(Cmd::<Never>::none().effect_groups().is_empty());
        assert!(
            Cmd::<Never>::from_effects(Vec::new())
                .effect_groups()
                .is_empty()
        );
    }

    #[test]
    fn retain_effects_drops_a_group_it_empties() {
        let cmd = Cmd::<Never>::batch([
            Cmd::from_effects(vec![Effect::Dismiss, Effect::RerunQuery]),
            Cmd::dismiss(),
        ])
        .retain_effects(|effect| matches!(effect, Effect::RerunQuery));
        assert_eq!(cmd.effect_groups(), [vec![Effect::RerunQuery]]);
    }

    #[test]
    fn batch_keeps_the_order_of_tasks_and_effects_apart() {
        let cmd = Cmd::batch([
            Cmd::task("b", async { 1_u8 }),
            Cmd::show_message("m"),
            Cmd::task("a", async { 2 }),
            Cmd::dismiss(),
        ]);

        assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(
            cmd.effects(),
            [Effect::ShowMessage("m".into()), Effect::Dismiss]
        );
    }

    #[test]
    fn a_later_task_under_the_same_key_replaces_the_earlier_one_of_the_batch() {
        let cmd = Cmd::batch([
            Cmd::task("poll", async { 1_u8 }),
            Cmd::task("other", async { 2 }),
            Cmd::run("poll", async { Ok(()) }),
        ]);

        assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["other", "poll"]);
        let (_, tasks) = cmd.into_parts();
        assert_eq!(tasks[1].kind(), TaskKind::Run);
    }

    #[test]
    fn a_cancel_after_a_task_of_the_same_key_leaves_only_the_cancel() {
        let cmd = Cmd::batch([Cmd::task("poll", async { 1_u8 }), Cmd::cancel("poll")]);

        let (_, tasks) = cmd.into_parts();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].kind(), TaskKind::Cancel);
    }

    #[test]
    fn commands_compare_by_effects_and_by_kind_and_key_of_their_tasks() {
        let same = |a: Cmd<u8>, b: Cmd<u8>| a == b;

        assert!(same(
            Cmd::task("k", async { 1 }),
            Cmd::task("k", async { 2 })
        ));
        assert!(!same(
            Cmd::task("k", async { 1 }),
            Cmd::task("other", async { 1 })
        ));
        assert!(!same(
            Cmd::task("k", async { 1 }),
            Cmd::run("k", async { Ok(()) })
        ));
        assert!(!same(Cmd::task("k", async { 1 }), Cmd::none()));
        assert!(!same(
            Cmd::batch([Cmd::dismiss(), Cmd::task("k", async { 1 })]),
            Cmd::task("k", async { 1 })
        ));
    }

    #[test]
    fn debug_lists_the_tasks_by_kind_and_key() {
        let cmd = Cmd::batch([Cmd::task("poll", async { 1_u8 }), Cmd::cancel("old")]);

        let text = format!("{cmd:?}");

        assert!(text.contains("Message:poll"), "{text}");
        assert!(text.contains("Cancel:old"), "{text}");
    }

    #[test]
    fn take_tasks_leaves_the_effects_and_empties_the_tasks() {
        let mut cmd = Cmd::batch([Cmd::dismiss(), Cmd::task("k", async { 1_u8 })]);

        let tasks = cmd.take_tasks();

        assert_eq!(tasks.len(), 1);
        assert_eq!(cmd.task_keys().count(), 0);
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
    }

    #[test]
    fn retain_effects_filters_the_effects_and_keeps_the_tasks() {
        let cmd = Cmd::batch([
            Cmd::dismiss(),
            Cmd::rerun_query(),
            Cmd::task("k", async { 1_u8 }),
        ])
        .retain_effects(|effect| matches!(effect, Effect::RerunQuery));

        assert_eq!(cmd.effects(), [Effect::RerunQuery]);
        assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["k"]);
    }

    #[test]
    fn from_effects_keeps_the_effects_in_order_and_has_no_task() {
        let cmd = Cmd::<Never>::from_effects(vec![Effect::RerunQuery, Effect::Dismiss]);

        assert_eq!(cmd.effects(), [Effect::RerunQuery, Effect::Dismiss]);
        assert_eq!(cmd.task_keys().count(), 0);
    }

    #[test]
    fn into_effects_drops_the_tasks() {
        let cmd = Cmd::batch([Cmd::dismiss(), Cmd::task("k", async { 1_u8 })]);

        assert_eq!(cmd.into_effects(), vec![vec![Effect::Dismiss]]);
    }

    #[test]
    fn a_never_message_reads_from_nothing() {
        let read: Result<crate::Never, _> = serde_json::from_str("null");
        assert!(
            read.is_err(),
            "no JSON stands for a value of a type without values"
        );
    }
}
