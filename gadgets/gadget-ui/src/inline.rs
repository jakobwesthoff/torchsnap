// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view: one framed answer the launcher shows above the
//! results.

use serde::{Deserialize, Serialize};

use crate::node::Content;
use crate::ui::Key;
use crate::{Action, Actions};

/// An inline view: a title, content to draw and the actions the user
/// can run on it. The fields are private so it can grow without a
/// source change in gadgets: they build it with [`inline`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>"))]
pub struct Inline<M> {
    key: Key,
    #[serde(default)]
    title: String,
    content: Content,
    #[serde(default, skip_serializing_if = "Actions::is_empty")]
    actions: Actions<M>,
}

/// Start an inline view. `key` identifies it within the gadget, `title`
/// is what a screen reader and the footer name it by.
pub fn inline<M>(
    key: impl Into<Key>,
    title: impl Into<String>,
    content: impl Into<Content>,
) -> Inline<M> {
    Inline {
        key: key.into(),
        title: title.into(),
        content: content.into(),
        actions: Actions::new(),
    }
}

impl<M> Inline<M> {
    /// The Enter action. The launcher has no default label for it.
    pub fn primary(mut self, label: impl Into<String>, message: M) -> Self {
        self.actions = self.actions.primary(label, message);
        self
    }

    /// The Cmd+Enter action. The launcher has no default label for it.
    pub fn secondary(mut self, label: impl Into<String>, message: M) -> Self {
        self.actions = self.actions.secondary(label, message);
        self
    }

    pub fn copy(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.copy(action);
        self
    }

    pub fn reveal(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.reveal(action);
        self
    }

    pub fn delete(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.delete(action);
        self
    }

    pub fn open_settings(mut self, action: impl Into<Action<M>>) -> Self {
        self.actions = self.actions.open_settings(action);
        self
    }

    /// Rank the inline against the other gadgets' inline views: 0 to
    /// 1 000, larger values count as 1 000.
    pub fn scored(self, score: u32) -> ScoredInline<M> {
        ScoredInline {
            score,
            inline: self,
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn title_text(&self) -> &str {
        &self.title
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn actions(&self) -> &Actions<M> {
        &self.actions
    }

    /// The nodes the inline takes in a tree: its own and its content's.
    pub fn wire_nodes(&self) -> usize {
        1 + self.content.wire_nodes()
    }

    /// The inline with every command turned into another by `convert`.
    pub(crate) fn map_commands<D>(
        &self,
        convert: &mut crate::encode::Convert<'_, M, D>,
    ) -> Result<Inline<D>, crate::encode::EncodeError> {
        Ok(Inline {
            key: self.key.clone(),
            title: self.title.clone(),
            content: self.content.clone(),
            actions: self.actions.map_commands(convert)?,
        })
    }

    /// The parts, for an encoder that takes the inline apart.
    pub fn into_parts(self) -> InlineParts<M> {
        InlineParts {
            key: self.key,
            title: self.title,
            content: self.content,
            actions: self.actions,
        }
    }
}

/// The parts of an [`Inline`], as [`Inline::into_parts`] returns them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct InlineParts<M> {
    pub key: Key,
    pub title: String,
    pub content: Content,
    pub actions: Actions<M>,
}

/// An inline view and its rank. Built with [`Inline::scored`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(bound(serialize = "M: Serialize", deserialize = "M: Deserialize<'de>"))]
#[non_exhaustive]
pub struct ScoredInline<M> {
    #[serde(default)]
    pub score: u32,
    pub inline: Inline<M>,
}

/// Ready-made content for the common answers.
pub mod content {
    use crate::Icon;
    use crate::build::{hstack, icon, text, vstack};
    use crate::node::{Align, Content, Gap};

    /// A value in display size with a muted caption below it, such as
    /// `4` over `2+2`.
    pub fn value(value: impl Into<String>, caption: impl Into<String>) -> Content {
        vstack()
            .gap(Gap::Medium)
            .child(text(value).display())
            .child(text(caption).caption().muted())
            .into()
    }

    /// A message that something went wrong, with a muted caption below it
    /// that names what was asked, such as a calculator's "Cannot divide by
    /// zero" over `1/0`. The message is a sentence in body text, which
    /// wraps at the frame's width; an icon in the danger tone marks it,
    /// since red text would be hard to read in the dark theme. The caption
    /// starts under the message, so the two read as one block beside the
    /// icon.
    pub fn error(message: impl Into<String>, caption: impl Into<String>) -> Content {
        hstack()
            .gap(Gap::Medium)
            .align(Align::Start)
            .child(
                icon(Icon::HeroIcon("exclamation-circle".into()))
                    .small()
                    .danger(),
            )
            .child(
                vstack()
                    .gap(Gap::Small)
                    .child(text(message))
                    .child(text(caption).caption().muted()),
            )
            .into()
    }
}
