// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Details a record carries beyond its line: named, multi-line text that
//! the row does not show but a copy of the record includes. The stack of
//! an error is the first kind (ADR 0087).

use std::borrow::Cow;
use std::sync::Arc;

use super::record::cut_middle;
use super::stack::Stack;

/// Most details a record keeps. Later ones are dropped.
pub const MAX_DETAILS: usize = 4;

/// Longest detail name a record keeps.
pub const MAX_DETAIL_NAME_BYTES: usize = 32;

/// Longest text body a record keeps. A stack is not cut here: it is
/// resolved on demand and cut by whoever writes it somewhere.
pub const MAX_DETAIL_TEXT_BYTES: usize = 64 * 1024;

/// What a detail holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailBody {
    /// Text that exists already.
    Text(Arc<str>),
    /// A captured stack, turned into text when somebody reads it.
    Stack(Stack),
}

/// One named detail of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    name: Cow<'static, str>,
    body: DetailBody,
}

impl Detail {
    /// The name of a stack detail.
    pub const STACK: &'static str = "stack";

    /// A detail of ready text.
    pub fn text_named(name: impl Into<Cow<'static, str>>, text: impl Into<Arc<str>>) -> Self {
        Self {
            name: name.into(),
            body: DetailBody::Text(text.into()),
        }
    }

    /// The stack of a record.
    pub fn stack(stack: Stack) -> Self {
        Self {
            name: Cow::Borrowed(Self::STACK),
            body: DetailBody::Stack(stack),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn body(&self) -> &DetailBody {
        &self.body
    }

    /// Whether [`text`](Self::text) has to do slow work the first time, so
    /// that the caller keeps it off the threads that draw.
    pub fn is_lazy(&self) -> bool {
        matches!(self.body, DetailBody::Stack(_))
    }

    /// The text of the detail. For a stack this resolves its symbols.
    pub fn text(&self) -> Arc<str> {
        match &self.body {
            DetailBody::Text(text) => Arc::clone(text),
            DetailBody::Stack(stack) => Arc::from(stack.text()),
        }
    }

    /// The caps every record applies to a detail on its way in.
    pub(super) fn capped(mut self) -> Self {
        if let Cow::Owned(_) | Cow::Borrowed(_) = &self.name
            && self.name.len() > MAX_DETAIL_NAME_BYTES
        {
            self.name = Cow::Owned(cut_middle(
                std::mem::take(&mut self.name).into_owned(),
                MAX_DETAIL_NAME_BYTES,
            ));
        }
        if let DetailBody::Text(text) = &self.body
            && text.len() > MAX_DETAIL_TEXT_BYTES
        {
            self.body = DetailBody::Text(Arc::from(cut_middle(
                text.to_string(),
                MAX_DETAIL_TEXT_BYTES,
            )));
        }
        self
    }

    /// What the detail counts against the buffer's byte bound: its name
    /// and, for text, its length. A stack has no text before it is read.
    pub(super) fn payload_bytes(&self) -> usize {
        self.name.len()
            + match &self.body {
                DetailBody::Text(text) => text.len(),
                DetailBody::Stack(_) => STACK_ALLOWANCE,
            }
    }
}

/// What an unresolved stack counts against the buffer's byte bound. The
/// frames of a capture take about this much.
const STACK_ALLOWANCE: usize = 2 * 1024;

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
