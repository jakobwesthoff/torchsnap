// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files inside the gadget's own archive.

use std::fmt;

use crate::torchsnap::host::assets as wit;

/// Why an asset call failed.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetsError {
    /// The path leaves the gadget root or is malformed.
    InvalidPath(String),
    /// No such file in the gadget.
    NotFound,
    /// The archive or the filesystem failed. The text is the diagnostic.
    Io(String),
    /// A failure no case above names.
    Other(String),
}

impl From<wit::AssetsError> for AssetsError {
    fn from(error: wit::AssetsError) -> Self {
        match error {
            wit::AssetsError::InvalidPath(why) => Self::InvalidPath(why),
            wit::AssetsError::NotFound => Self::NotFound,
            wit::AssetsError::Io(why) => Self::Io(why),
            wit::AssetsError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for AssetsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(why) => write!(f, "invalid path: {why}"),
            Self::NotFound => f.write_str("not found"),
            Self::Io(why) => write!(f, "io error: {why}"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for AssetsError {}

/// The contents of the file at `path`, relative to the gadget root.
pub fn read(path: &str) -> Result<Vec<u8>, AssetsError> {
    crate::imports::assets::read(path).map_err(Into::into)
}

/// Whether the file at `path` exists inside the gadget.
pub fn exists(path: &str) -> Result<bool, AssetsError> {
    crate::imports::assets::exists(path).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torchsnap::host::assets::AssetsError as Wit;

    #[test]
    fn each_case_of_the_host_error_arrives_as_its_own() {
        let cases = [
            (
                Wit::InvalidPath("a".into()),
                AssetsError::InvalidPath("a".into()),
            ),
            (Wit::NotFound, AssetsError::NotFound),
            (Wit::Io("b".into()), AssetsError::Io("b".into())),
            (Wit::Other("c".into()), AssetsError::Other("c".into())),
        ];
        for (wit, expected) in cases {
            assert_eq!(AssetsError::from(wit), expected);
        }
    }

    #[test]
    fn the_error_names_its_case() {
        assert_eq!(AssetsError::NotFound.to_string(), "not found");
        assert_eq!(AssetsError::Io("disk".into()).to_string(), "io error: disk");
    }

    #[test]
    fn the_calls_reach_the_fakes() {
        let fakes = crate::testing::fakes();
        fakes.put_asset("data/a.txt", b"x");
        assert_eq!(read("data/a.txt").expect("reads"), b"x");
        assert!(exists("data/a.txt").expect("answers"));
        assert!(matches!(read("none"), Err(AssetsError::NotFound)));
    }
}
