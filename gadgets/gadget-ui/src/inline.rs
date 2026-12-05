// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view: one framed answer the launcher shows above the
//! results.

use crate::node::Content;
use crate::ui::Key;
use crate::{Action, Actions};

/// An inline view: a title, content to draw and the actions the user
/// can run on it. The fields are private so it can grow without a
/// source change in gadgets: they build it with [`inline`].
#[derive(Debug, Clone, PartialEq)]
pub struct Inline<M> {
    key: Key,
    title: String,
    content: Content,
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
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ScoredInline<M> {
    pub score: u32,
    pub inline: Inline<M>,
}

/// Ready-made content for the common answers.
pub mod content {
    use crate::build::{text, vstack};
    use crate::node::{Content, Gap};

    /// A value in display size with a muted caption below it, such as
    /// `4` over `2+2`.
    pub fn value(value: impl Into<String>, caption: impl Into<String>) -> Content {
        vstack()
            .gap(Gap::Medium)
            .child(text(value).display())
            .child(text(caption).caption().muted())
            .into()
    }

    /// The shape of [`value`] with the message in the danger tone.
    pub fn error(message: impl Into<String>, caption: impl Into<String>) -> Content {
        vstack()
            .gap(Gap::Medium)
            .child(text(message).display().danger())
            .child(text(caption).caption().muted())
            .into()
    }
}
