// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and paths with the system's default application.
//!
//! The manifest's `[permissions.opener]` section grants each of the calls.

use std::fmt;

use crate::torchsnap::host::opener as wit;

/// Why an open or a reveal failed.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenerError {
    /// The manifest does not grant the call; the text says which grant.
    PermissionDenied(String),
    /// The URL does not parse.
    InvalidUrl(String),
    /// The path is not absolute.
    InvalidPath(String),
    /// The system's opener failed. The text is its diagnostic.
    Other(String),
}

impl From<wit::OpenerError> for OpenerError {
    fn from(error: wit::OpenerError) -> Self {
        match error {
            wit::OpenerError::PermissionDenied(why) => Self::PermissionDenied(why),
            wit::OpenerError::InvalidUrl(why) => Self::InvalidUrl(why),
            wit::OpenerError::InvalidPath(why) => Self::InvalidPath(why),
            wit::OpenerError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for OpenerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied(why) => write!(f, "not permitted: {why}"),
            Self::InvalidUrl(why) => write!(f, "invalid URL: {why}"),
            Self::InvalidPath(why) => write!(f, "invalid path: {why}"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for OpenerError {}

/// Open `url` with the system's handler for its scheme.
pub fn open_url(url: &str) -> Result<(), OpenerError> {
    crate::imports::opener::open_url(url).map_err(Into::into)
}

/// Open the absolute `path` with the application registered for its type.
pub fn open_path(path: &str) -> Result<(), OpenerError> {
    crate::imports::opener::open_path(path).map_err(Into::into)
}

/// Show the absolute `path` in the file manager.
pub fn reveal_path(path: &str) -> Result<(), OpenerError> {
    crate::imports::opener::reveal_path(path).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torchsnap::host::opener::OpenerError as Wit;

    #[test]
    fn each_case_of_the_host_error_arrives_as_its_own() {
        let cases = [
            (
                Wit::PermissionDenied("a".into()),
                OpenerError::PermissionDenied("a".into()),
            ),
            (
                Wit::InvalidUrl("b".into()),
                OpenerError::InvalidUrl("b".into()),
            ),
            (
                Wit::InvalidPath("c".into()),
                OpenerError::InvalidPath("c".into()),
            ),
            (Wit::Other("d".into()), OpenerError::Other("d".into())),
        ];
        for (wit, expected) in cases {
            assert_eq!(OpenerError::from(wit), expected);
        }
    }

    #[test]
    fn the_error_names_its_case() {
        assert_eq!(
            OpenerError::InvalidPath("relative path".into()).to_string(),
            "invalid path: relative path"
        );
        assert_eq!(
            OpenerError::Other("no handler".into()).to_string(),
            "no handler"
        );
    }

    #[test]
    fn the_calls_reach_the_fakes() {
        let fakes = crate::testing::fakes();
        open_url("https://example.com").expect("opens");
        open_path("/tmp/a").expect("opens");
        reveal_path("/tmp/a").expect("reveals");
        assert_eq!(fakes.opened().len(), 3);
        fakes.fail_opener(true);
        assert!(matches!(
            open_url("https://example.com"),
            Err(OpenerError::Other(_))
        ));
    }
}
