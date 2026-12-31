// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard watch host import
//
// Hands the gadget the copies that wait for it, each format
// as a blob. The blobs share their bytes with the queue of
// `ClipboardWatchService`, so taking a copy copies nothing.
// =========================================================

use std::sync::Arc;

use crate::bindings::torchsnap::host::clipboard_types::{ClipFormat as WireFormat, ClipItem};
use crate::bindings::torchsnap::host::clipboard_watch as wit;
use torchsnap_gadget_services::host_api::clipboard::ClipFormat;

use super::super::GadgetState;

impl From<ClipFormat> for WireFormat {
    fn from(format: ClipFormat) -> Self {
        match format {
            ClipFormat::Text => Self::Text,
            ClipFormat::Files => Self::Files,
            ClipFormat::Html => Self::Html,
            ClipFormat::Rtf => Self::Rtf,
            ClipFormat::Image(format) => Self::Image(format.into()),
        }
    }
}

impl wit::Host for GadgetState {
    fn take_change(&mut self) -> wasmtime::Result<Option<wit::ClipboardChange>> {
        // Off the queue first: from here on only the handles keep the
        // content, which the gadget's bound on held blobs counts.
        let Some(copy) = self.caps().clipboard_watch().take() else {
            return Ok(None);
        };
        let contents = copy
            .contents
            .iter()
            .map(|item| {
                Ok(ClipItem {
                    format: item.format.clone().into(),
                    content: self.hold_blob(Arc::clone(&item.content))?,
                })
            })
            .collect::<wasmtime::Result<_>>()?;
        Ok(Some(wit::ClipboardChange {
            contents,
            transient: copy.transient,
            auto_generated: copy.auto_generated,
            source_app: copy.source_app.clone(),
        }))
    }
}

#[cfg(test)]
#[path = "clipboard_watch_tests.rs"]
mod tests;
