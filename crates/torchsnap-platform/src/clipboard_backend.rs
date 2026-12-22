// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The backends of `torchsnap-clipboard` as the platform's service.

use std::time::Duration;

use crate::{
    ClipContent, Clipboard, OnChange, PlatformError, PlatformResult, WatchHandle, WriteMarks,
};

pub(crate) struct Backend<C>(pub(crate) C);

impl<C: torchsnap_clipboard::Clipboard> Clipboard for Backend<C> {
    fn watch(&self, on_change: OnChange) -> PlatformResult<WatchHandle> {
        self.0
            .watch(on_change)
            .map_err(|error| PlatformError::failed("Clipboard::watch", error))
    }

    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> PlatformResult<()> {
        self.0
            .write(contents, marks)
            .map_err(|error| PlatformError::failed("Clipboard::write", error))
    }

    fn hand_off(&self, limit: Duration) {
        self.0.hand_off(limit);
    }
}

#[cfg(test)]
#[path = "clipboard_backend_tests.rs"]
mod tests;
