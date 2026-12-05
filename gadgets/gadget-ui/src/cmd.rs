// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fmt;
use std::marker::PhantomData;

use crate::Prop;
use crate::ui::Key;

/// A type with no values. `Cmd<Never>` is a command that carries no task,
/// which is all an entry point without a message loop can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Never {}

/// A request to open one of the calling gadget's own views.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ViewRequest {
    pub view: String,
    pub argument: Option<String>,
    pub query: Option<String>,
}

impl ViewRequest {
    /// A request by view name. The typed constructor that names a view
    /// through its type replaces this one when views exist.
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
    Close,
    OpenView(ViewRequest),
    OpenSettings,
    ShowMessage(String),
    SetQuery(String),
    Select(Key),
    /// Gadget scope: ask the gadget's `search` again for the query on screen.
    RefreshSearch,
    /// Gadget scope: a failure after `enable`, shown on the gadget's card
    /// in Settings.
    ReportProblem(String),
    /// A kind the typed cases do not cover.
    Extension {
        kind: String,
        args: Vec<Prop>,
    },
}

impl Effect {
    /// The case's kebab-case name, for the console records that say an
    /// effect was dropped.
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Dismiss => "dismiss",
            Effect::Close => "close",
            Effect::OpenView(_) => "open-view",
            Effect::OpenSettings => "open-settings",
            Effect::ShowMessage(_) => "show-message",
            Effect::SetQuery(_) => "set-query",
            Effect::Select(_) => "select",
            Effect::RefreshSearch => "refresh-search",
            Effect::ReportProblem(_) => "report-problem",
            Effect::Extension { .. } => "extension",
        }
    }
}

/// What gadget code asks the host to do. A value, so tests assert on it.
#[must_use]
pub struct Cmd<M> {
    effects: Vec<Effect>,
    // The message type is only a promise about tasks, which arrive
    // later; `fn() -> M` keeps `Cmd` free of `M`'s auto traits and bounds.
    message: PhantomData<fn() -> M>,
}

impl<M> Cmd<M> {
    fn of(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            message: PhantomData,
        }
    }

    pub fn none() -> Self {
        Self::of(Vec::new())
    }

    /// All the commands, in order.
    pub fn batch(commands: impl IntoIterator<Item = Cmd<M>>) -> Self {
        Self::of(commands.into_iter().flat_map(|cmd| cmd.effects).collect())
    }

    pub fn dismiss() -> Self {
        Self::of(vec![Effect::Dismiss])
    }

    pub fn close() -> Self {
        Self::of(vec![Effect::Close])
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

    pub fn extension(kind: impl Into<String>, args: Vec<Prop>) -> Self {
        Self::of(vec![Effect::Extension {
            kind: kind.into(),
            args,
        }])
    }

    /// The effects, in the order they were asked for.
    pub fn effects(&self) -> &[Effect] {
        &self.effects
    }

    pub fn into_effects(self) -> Vec<Effect> {
        self.effects
    }
}

// Written by hand: derives would demand `M: Debug`, `M: Clone` and
// `M: PartialEq` although `M` is never stored.
impl<M> Default for Cmd<M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<M> fmt::Debug for Cmd<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cmd")
            .field("effects", &self.effects)
            .finish()
    }
}

impl<M> Clone for Cmd<M> {
    fn clone(&self) -> Self {
        Self::of(self.effects.clone())
    }
}

impl<M> PartialEq for Cmd<M> {
    fn eq(&self, other: &Self) -> bool {
        self.effects == other.effects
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
            (Effect::Close, "close"),
            (Effect::OpenView(ViewRequest::named("v")), "open-view"),
            (Effect::OpenSettings, "open-settings"),
            (Effect::ShowMessage("m".into()), "show-message"),
            (Effect::SetQuery("q".into()), "set-query"),
            (Effect::Select("k".into()), "select"),
            (Effect::RefreshSearch, "refresh-search"),
            (Effect::ReportProblem("p".into()), "report-problem"),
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
            (Cmd::close(), Effect::Close),
            (Cmd::open_view(request.clone()), Effect::OpenView(request)),
            (Cmd::open_settings(), Effect::OpenSettings),
            (Cmd::show_message("hi"), Effect::ShowMessage("hi".into())),
            (Cmd::set_query("q"), Effect::SetQuery("q".into())),
            (Cmd::select("row-1"), Effect::Select("row-1".into())),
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
            assert_eq!(cmd.into_effects(), vec![effect]);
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
        assert_eq!(cmd.clone(), cmd);
        assert!(format!("{cmd:?}").contains("Dismiss"));
    }
}
