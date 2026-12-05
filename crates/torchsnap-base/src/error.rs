// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Error plumbing
//
// The pieces every crate of the host shares for errors (ADR 0041):
// a boxed cause for `#[source]` fields, a one-line rendering of a
// source chain, a way to find a concrete cause in a chain, and the
// shared error that views keep in their state.
// =========================================================

use std::fmt;
use std::sync::Arc;

/// `Cause` and `Chain` live with the manifest rules, whose errors are
/// built from them, so the host and a gadget's tests print one way.
pub use torchsnap_gadget_manifest::chain::{Cause, Chain};

/// The first error of type `T` among `error`'s sources, `error`
/// included.
///
/// A cause that entered through `anyhow::Error::from` without
/// `.context(..)` hides its own node: anyhow's wrapper forwards
/// `source()` to the cause's source. Convert with `.context(..)` or box
/// the typed error, and `T` shows up here.
pub fn find_source<'a, T: std::error::Error + 'static>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a T> {
    std::iter::successors(Some(error), |error| error.source())
        .find_map(|error| error.downcast_ref::<T>())
}

/// A failure that a view or a model keeps in its state. The view renders
/// it when it draws, so the producer does not have to decide the text.
///
/// Equality is by identity: two clones of one failure are equal, two
/// failures never are, which is what a state that compares itself to
/// decide whether to redraw needs.
///
/// `SharedError` is not a `std::error::Error` and has no blanket
/// `From<E>`: that would overlap `From<anyhow::Error>`, since coherence
/// cannot assume a foreign type never implements `Error`.
#[derive(Clone)]
pub struct SharedError(Arc<anyhow::Error>);

impl SharedError {
    /// Share a typed error.
    pub fn new(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self(Arc::new(anyhow::Error::new(error)))
    }
}

impl SharedError {
    /// Share a failure that has only a message, such as a refusal the OS
    /// words itself.
    pub fn msg(message: impl fmt::Display + fmt::Debug + Send + Sync + 'static) -> Self {
        Self(Arc::new(anyhow::Error::msg(message)))
    }
}

impl From<anyhow::Error> for SharedError {
    fn from(error: anyhow::Error) -> Self {
        Self(Arc::new(error))
    }
}

impl std::ops::Deref for SharedError {
    type Target = anyhow::Error;

    fn deref(&self) -> &anyhow::Error {
        &self.0
    }
}

impl PartialEq for SharedError {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SharedError {}

/// The whole chain on one line, the same as `{:#}`, so `{}` and `{:#}`
/// agree on a `SharedError`.
impl fmt::Display for SharedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#}", self.0)
    }
}

/// One line like `Display`, because the multi-line `Caused by:` form of
/// `anyhow`'s `Debug` makes a log line that embeds a state value span
/// several lines.
impl fmt::Debug for SharedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SharedError({self})")
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
