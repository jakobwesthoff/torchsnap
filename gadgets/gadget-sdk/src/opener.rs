// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening URLs and paths with the system's default application.
//!
//! The manifest's `[permissions.opener]` section grants each of the calls.

use crate::torchsnap::host::opener as wit;

wit_error! {
    mirrors wit::OpenerError;
    /// Why an open or a reveal failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum OpenerError {
        /// The manifest does not grant the call; the text says which grant.
        PermissionDenied(why: String) => "not permitted: {why}",
        /// The URL does not parse.
        InvalidUrl(why: String) => "invalid URL: {why}",
        /// The path is not absolute.
        InvalidPath(why: String) => "invalid path: {why}",
        /// The system's opener failed. The text is its diagnostic.
        Other(why: String) => "{why}",
    }
}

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
#[path = "opener_tests.rs"]
mod tests;
