// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The roots of a gadget's trees besides a view's and a stats item's,
//! which are a `Primitive` each.

use serde::{Deserialize, Serialize};

use crate::text::Line;
use crate::{Actions, Key, Primitive};

impl<A> InlineTree<A> {
    /// An inline view keyed `key` with `content`, scored 0 and without
    /// actions.
    pub fn new(key: impl Into<Key>, title: impl Into<Line>, content: Primitive<A>) -> Self {
        InlineTree {
            key: key.into(),
            title: title.into(),
            score: 0,
            actions: Actions::new(),
            content,
        }
    }

    #[must_use]
    pub fn scored(mut self, score: u32) -> Self {
        self.score = score;
        self
    }

    #[must_use]
    pub fn with_actions(mut self, actions: Actions<A>) -> Self {
        self.actions = actions;
        self
    }

    /// The inline view with every command of its actions and its content
    /// turned into another by `convert`; the first that does not convert
    /// fails it.
    pub fn try_map_commands<B, E>(
        &self,
        convert: &mut dyn FnMut(&A) -> Result<B, E>,
    ) -> Result<InlineTree<B>, E> {
        let actions = self.actions.try_map(convert).map_err(|(_, error)| error)?;
        let content = self.content.try_map_commands(convert)?;
        Ok(InlineTree {
            key: self.key.clone(),
            title: self.title.clone(),
            score: self.score,
            actions,
            content,
        })
    }
}

/// The highest score an inline view may claim; a higher one is refused.
pub const MAX_INLINE_SCORE: u32 = 1_000;

/// An inline view: one entry above the results, whose `content` shows what
/// the query computes, such as a calculator's result. The host ranks it by
/// `score` against the results and runs its `actions` as it runs a result
/// row's. Its content is display only: no actionable, no collection, no
/// scrolling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InlineTree<A> {
    pub key: Key,
    /// What a screen reader and the action panel call the entry.
    pub title: Line,
    #[serde(default, skip_serializing_if = "crate::is_default")]
    pub score: u32,
    #[serde(default = "Actions::new", skip_serializing_if = "Actions::is_empty")]
    pub actions: Actions<A>,
    pub content: Primitive<A>,
}
