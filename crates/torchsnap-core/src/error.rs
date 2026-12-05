// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Error plumbing
//
// The pieces every crate of the host shares for errors (ADR 0095):
// a boxed cause for `#[source]` fields, a one-line rendering of a
// source chain, a way to find a concrete cause in a chain, and the
// shared error that views keep in their state.
// =========================================================

use std::fmt;
use std::sync::Arc;

/// The cause of a boundary error that comes from another crate, from
/// `anyhow`, or from a message with no error behind it.
///
/// A `Cause` built from an `anyhow::Error` cannot be downcast, because
/// anyhow boxes its own wrapper. A caller that must branch on the
/// concrete type builds the `Cause` from the typed error itself.
pub type Cause = Box<dyn std::error::Error + Send + Sync + 'static>;

/// An error and its sources on one line, `outer: inner: root`, the form
/// `anyhow` prints for `{:#}`. A thiserror type's `{:#}` prints only its
/// own message, so log lines and copied details render it through this.
pub struct Chain<'a>(pub &'a (dyn std::error::Error + 'static));

impl fmt::Display for Chain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)?;
        let mut source = self.0.source();
        while let Some(cause) = source {
            write!(f, ": {cause}")?;
            source = cause.source();
        }
        Ok(())
    }
}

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
mod tests {
    use std::io;

    use anyhow::Context as _;

    use super::*;

    #[derive(Debug, thiserror::Error)]
    #[error("could not read the file")]
    struct ReadFailed(#[source] io::Error);

    fn missing() -> io::Error {
        io::Error::new(io::ErrorKind::NotFound, "no such file")
    }

    #[test]
    fn chain_prints_the_outer_message_and_every_source() {
        let error = ReadFailed(missing());
        assert_eq!(
            Chain(&error).to_string(),
            "could not read the file: no such file"
        );
    }

    #[test]
    fn chain_of_an_error_without_source_is_its_message() {
        assert_eq!(Chain(&missing()).to_string(), "no such file");
    }

    #[test]
    fn find_source_returns_the_error_itself_when_it_has_the_type() {
        let error = ReadFailed(missing());
        assert!(find_source::<ReadFailed>(&error).is_some());
    }

    #[test]
    fn find_source_walks_down_to_an_inner_cause() {
        let error = ReadFailed(missing());
        let found = find_source::<io::Error>(&error).expect("the io error is the source");
        assert_eq!(found.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn find_source_finds_a_cause_below_an_anyhow_context() {
        let anyhow_error = Err::<(), _>(missing())
            .context("read the manifest")
            .expect_err("the read fails");
        let cause: Cause = anyhow_error.into();
        let found = find_source::<io::Error>(cause.as_ref());
        assert_eq!(
            found
                .expect("a context layer keeps the io error as a node")
                .kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn find_source_is_none_for_a_type_that_is_not_in_the_chain() {
        let error = ReadFailed(missing());
        assert!(find_source::<std::fmt::Error>(&error).is_none());
    }

    #[test]
    fn clones_of_one_failure_are_equal_and_two_failures_are_not() {
        let first = SharedError::new(missing());
        let second = SharedError::new(missing());
        assert_eq!(first, first.clone());
        assert_ne!(first, second);
    }

    #[test]
    fn a_message_only_failure_displays_its_message() {
        let error = SharedError::msg("HotKey already registered");
        assert_eq!(error.to_string(), "HotKey already registered");
        assert_eq!(error, error.clone());
    }

    #[test]
    fn display_and_debug_print_the_whole_chain_on_one_line() {
        let error = SharedError::from(
            Err::<(), _>(missing())
                .context("read the manifest")
                .expect_err("the read fails"),
        );
        assert_eq!(error.to_string(), "read the manifest: no such file");
        assert_eq!(format!("{error:#}"), "read the manifest: no such file");
        assert_eq!(
            format!("{error:?}"),
            "SharedError(read the manifest: no such file)"
        );
    }

    #[test]
    fn new_keeps_a_typed_error_reachable_through_deref() {
        let error = SharedError::new(ReadFailed(missing()));
        assert!(error.downcast_ref::<ReadFailed>().is_some());
    }
}
