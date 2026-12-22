// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System Clipboard Port
//
// The clipboard of the system as the clipboard history uses it:
// it watches the changes and writes an entry back.
// =========================================================

use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, OnChange, WatchHandle, WriteMarks,
};

pub trait SystemClipboard: Send + Sync {
    /// Calls `on_change` for every change after this call, on a thread of
    /// its own, until the handle is dropped. The drop waits for a call
    /// that is running, so whoever drops the handle must hold no lock the
    /// callback takes.
    fn watch(&self, on_change: OnChange) -> anyhow::Result<WatchHandle>;

    /// Puts `contents` on the clipboard as one copy, with `marks` beside
    /// them.
    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> anyhow::Result<()>;
}
