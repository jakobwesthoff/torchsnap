// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard host import
//
// Thin bridge layer converting between WIT types and the
// native `ClipboardCap`. Read access is intentionally not
// exposed, see the `clipboard` interface doc in the WIT.
// =========================================================

use crate::bindings::torchsnap::host::clipboard as wit;
use torchsnap_gadget_services::caps::ClipboardCapError;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, WriteMarks};

use super::super::GadgetState;

impl From<ClipboardCapError> for wit::ClipboardError {
    fn from(e: ClipboardCapError) -> Self {
        match e {
            ClipboardCapError::Denied(_) => Self::Denied(e.guest_message()),
            ClipboardCapError::Refused(_) | ClipboardCapError::BackendFailure(_) => {
                Self::Other(e.guest_message())
            }
        }
    }
}

impl From<wit::ClipContent> for ClipContent {
    fn from(content: wit::ClipContent) -> Self {
        match content {
            wit::ClipContent::Text(text) => Self::Text(text),
            wit::ClipContent::Html(html) => Self::Html(html),
            wit::ClipContent::Rtf(rtf) => Self::Rtf(rtf),
            wit::ClipContent::Files(paths) => {
                Self::Files(paths.into_iter().map(Into::into).collect())
            }
            wit::ClipContent::Image(png) => Self::Image(png),
        }
    }
}

impl From<wit::WriteMarks> for WriteMarks {
    fn from(marks: wit::WriteMarks) -> Self {
        Self {
            own_write: marks.own_write,
            concealed: marks.concealed,
        }
    }
}

impl wit::Host for GadgetState {
    fn write(
        &mut self,
        contents: Vec<wit::ClipContent>,
        marks: wit::WriteMarks,
    ) -> Result<(), wit::ClipboardError> {
        let contents = contents.into_iter().map(Into::into).collect();
        let written = self
            .require_user_action()
            .map_err(ClipboardCapError::Denied)
            .and_then(|()| self.caps().clipboard().write(contents, &marks.into()));
        self.logged("gadget.cap.clipboard", "write", written)
            .map_err(Into::into)
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
