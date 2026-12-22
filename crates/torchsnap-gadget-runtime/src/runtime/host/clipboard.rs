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

use crate::bindings;
use torchsnap_gadget_services::caps::ClipboardCapError;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, WriteMarks};

use super::super::GadgetState;

impl From<ClipboardCapError> for bindings::torchsnap::host::clipboard::ClipboardError {
    fn from(e: ClipboardCapError) -> Self {
        Self::Other(e.guest_message())
    }
}

impl bindings::torchsnap::host::clipboard::Host for GadgetState {
    fn write_text(
        &mut self,
        text: String,
    ) -> Result<(), bindings::torchsnap::host::clipboard::ClipboardError> {
        let written = self
            .caps()
            .clipboard()
            .write(vec![ClipContent::Text(text)], &WriteMarks::default());
        self.logged("gadget.cap.clipboard", "write_text", written)
            .map_err(Into::into)
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
