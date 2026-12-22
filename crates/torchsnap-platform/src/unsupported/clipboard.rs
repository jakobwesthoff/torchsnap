// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{
    ClipContent, Clipboard, OnChange, PlatformError, PlatformResult, WatchHandle, WriteMarks,
};

use super::Unsupported;

impl Clipboard for Unsupported {
    fn watch(&self, _on_change: OnChange) -> PlatformResult<WatchHandle> {
        Err(PlatformError::Unsupported {
            operation: "Clipboard::watch",
        })
    }

    fn write(&self, _contents: Vec<ClipContent>, _marks: &WriteMarks) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Clipboard::write",
        })
    }
}
