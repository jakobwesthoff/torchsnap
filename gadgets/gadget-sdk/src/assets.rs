// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files inside the gadget's own archive.

use crate::torchsnap::host::assets as wit;

wit_error! {
    mirrors wit::AssetsError;
    /// Why an asset call failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum AssetsError {
        /// The path leaves the gadget root or is malformed.
        InvalidPath(why: String) => "invalid path: {why}",
        /// No such file in the gadget.
        NotFound => "not found",
        /// The archive or the filesystem failed. The text is the diagnostic.
        Io(why: String) => "io error: {why}",
        /// A failure no case above names.
        Other(why: String) => "{why}",
    }
}

/// The contents of the file at `path`, relative to the gadget root.
pub fn read(path: &str) -> Result<Vec<u8>, AssetsError> {
    crate::imports::assets::read(path).map_err(Into::into)
}

/// Whether the file at `path` exists inside the gadget.
pub fn exists(path: &str) -> Result<bool, AssetsError> {
    crate::imports::assets::exists(path).map_err(Into::into)
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
