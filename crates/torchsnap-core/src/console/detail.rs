// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Details a record carries beyond its line: named, multi-line text that
//! the row does not show but a copy of the record includes. The stack of
//! an error is the first kind (ADR 0109).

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
mod tests {
    use super::*;

    #[test]
    fn a_text_detail_returns_its_text_and_is_not_lazy() {
        let detail = Detail::text_named("request", "GET /\nHost: x");
        assert_eq!(detail.name(), "request");
        assert_eq!(&*detail.text(), "GET /\nHost: x");
        assert!(!detail.is_lazy());
    }

    #[test]
    fn a_stack_detail_is_named_stack_and_lazy_and_resolves_on_text() {
        let _serial = super::super::stack::serial();
        let detail = Detail::stack(Stack::capture_unbudgeted());
        assert_eq!(detail.name(), Detail::STACK);
        assert!(detail.is_lazy());
        assert!(
            detail
                .text()
                .contains("a_stack_detail_is_named_stack_and_lazy_and_resolves_on_text")
        );
    }

    #[test]
    fn a_long_name_and_a_long_text_are_cut() {
        let detail =
            Detail::text_named("n".repeat(100), "t".repeat(MAX_DETAIL_TEXT_BYTES * 2)).capped();
        assert!(
            detail.name().len() <= MAX_DETAIL_NAME_BYTES,
            "{}",
            detail.name()
        );
        assert!(detail.text().len() <= MAX_DETAIL_TEXT_BYTES);
        assert!(detail.text().contains("bytes left out"));
    }

    #[test]
    fn a_stack_is_not_cut_on_the_way_in() {
        let stack = Stack::capture_unbudgeted();
        let capped = Detail::stack(stack.clone()).capped();
        assert_eq!(capped.body(), &DetailBody::Stack(stack));
    }

    #[test]
    fn the_bytes_a_detail_counts_are_its_name_and_text() {
        assert_eq!(Detail::text_named("abc", "12345").payload_bytes(), 8);
        assert_eq!(
            Detail::stack(Stack::capture_unbudgeted()).payload_bytes(),
            Detail::STACK.len() + STACK_ALLOWANCE
        );
    }
}
