// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The error pieces the manifest errors are built from and printed with:
//! a boxed cause for `#[source]` fields and a one-line rendering of a
//! source chain. The host re-exports both from its `error` module, so a
//! refusal reads the same in the host and in a gadget's tests.

use std::fmt;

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

#[cfg(test)]
mod tests {
    use std::io;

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
}
