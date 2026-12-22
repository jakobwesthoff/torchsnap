// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The marks every backend shares.

use crate::ContentOrigin;

/// The type `write` offers, without data, along with the content, so the
/// watch recognises Torchsnap's own write.
pub(crate) const OWN_WRITE_TYPE: &str = "app.torchsnap.clipboard-self-write";

/// Content is read only for a change that is neither an own write nor
/// concealed: the history keeps neither, and a password is never read.
pub(crate) fn reads_content(origin: &ContentOrigin) -> bool {
    !origin.own_write && !origin.concealed
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
