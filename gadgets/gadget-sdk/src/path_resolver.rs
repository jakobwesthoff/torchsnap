// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's values for the `${name}` variables of a manifest, for a
//! gadget that builds the command arguments a `path-under` rule accepts.
//!
//! The manifest needs `path-resolver = true` under `[permissions]`. Without
//! it the host does not start the gadget.

use crate::torchsnap::host::path_resolver as wit;

wit_error! {
    mirrors wit::ResolveError;
    /// Why a template did not resolve.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ResolveError {
        /// A `${name}` token names a variable the host does not know.
        UnknownVariable(name: String) => "unknown variable `{name}`",
        /// A `${` is not closed by `}`. The text is what follows the `${`.
        Unterminated(rest: String) => "unterminated `${{{rest}`",
        /// A failure no case above names.
        Other(why: String) => "{why}",
    }
}

/// `template` with each `${name}` replaced by the host's value.
pub fn resolve(template: &str) -> Result<String, ResolveError> {
    crate::imports::path_resolver::resolve(template).map_err(Into::into)
}

#[cfg(test)]
#[path = "path_resolver_tests.rs"]
mod tests;
