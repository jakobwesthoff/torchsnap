// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's values for the `${name}` variables of a manifest, for a
//! gadget that builds the command arguments a `path-under` rule accepts.

use std::fmt;

use crate::torchsnap::host::path_resolver as wit;

/// Why a template did not resolve.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    /// A `${name}` token names a variable the host does not know.
    UnknownVariable(String),
    /// A `${` is not closed by `}`. The text is what follows the `${`.
    Unterminated(String),
    /// A failure no case above names.
    Other(String),
}

impl From<wit::ResolveError> for ResolveError {
    fn from(error: wit::ResolveError) -> Self {
        match error {
            wit::ResolveError::UnknownVariable(name) => Self::UnknownVariable(name),
            wit::ResolveError::Unterminated(rest) => Self::Unterminated(rest),
            wit::ResolveError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownVariable(name) => write!(f, "unknown variable `{name}`"),
            Self::Unterminated(rest) => write!(f, "unterminated `${{{rest}`"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ResolveError {}

/// `template` with each `${name}` replaced by the host's value.
pub fn resolve(template: &str) -> Result<String, ResolveError> {
    crate::imports::path_resolver::resolve(template).map_err(Into::into)
}

#[cfg(test)]
#[path = "path_resolver_tests.rs"]
mod tests;
