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
mod tests {
    use super::*;
    use crate::torchsnap::host::path_resolver::ResolveError as Wit;

    #[test]
    fn each_case_of_the_host_error_arrives_as_its_own() {
        let cases = [
            (
                Wit::UnknownVariable("a".into()),
                ResolveError::UnknownVariable("a".into()),
            ),
            (
                Wit::Unterminated("b".into()),
                ResolveError::Unterminated("b".into()),
            ),
            (Wit::Other("c".into()), ResolveError::Other("c".into())),
        ];
        for (wit, expected) in cases {
            assert_eq!(ResolveError::from(wit), expected);
        }
    }

    #[test]
    fn the_error_names_what_is_wrong() {
        assert_eq!(
            ResolveError::UnknownVariable("nope".into()).to_string(),
            "unknown variable `nope`"
        );
        assert_eq!(
            ResolveError::Unterminated("home".into()).to_string(),
            "unterminated `${home`"
        );
    }

    #[test]
    fn a_template_resolves_through_the_fakes() {
        let fakes = crate::testing::fakes();
        fakes.set_path_variable("home", "/Users/x");
        assert_eq!(resolve("${home}/a").expect("resolves"), "/Users/x/a");
        assert!(matches!(
            resolve("${nope}"),
            Err(ResolveError::UnknownVariable(_))
        ));
    }
}
