// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use crate::{
    ClipContent, Clipboard, ClipboardChange, OnChange, PlatformResult, WatchHandle, WriteMarks,
};

use super::{ClipboardWatcher, Fake};

/// What `Clipboard::write` got last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardWrite {
    pub contents: Vec<ClipContent>,
    pub marks: WriteMarks,
}

impl Clipboard for Fake {
    fn watch(&self, on_change: OnChange) -> PlatformResult<WatchHandle> {
        self.record("Clipboard::watch", "")?;
        self.state().clipboard_watcher = Some(ClipboardWatcher(on_change));
        let fake = self.clone();
        Ok(WatchHandle::new(move || {
            // Taken out first: the callback may hold the last handle to
            // something that uses the fake when it goes.
            let watcher = fake.state().clipboard_watcher.take();
            drop(watcher);
        }))
    }

    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> PlatformResult<()> {
        self.record("Clipboard::write", format!("{contents:?}"))?;
        self.state().clipboard = Some(ClipboardWrite {
            contents,
            marks: marks.clone(),
        });
        Ok(())
    }

    fn hand_off(&self, _limit: Duration) {
        self.record_infallible("Clipboard::hand_off", "");
    }
}

impl Fake {
    /// Another app's copy, as the running watch reports it.
    pub fn copy(&self, change: ClipboardChange) {
        // The callback runs without the state's lock, so it may call the
        // fake.
        let watcher = self.state().clipboard_watcher.take();
        if let Some(mut watcher) = watcher {
            (watcher.0)(change);
            self.state().clipboard_watcher = Some(watcher);
        }
    }

    /// The text of the last write, if it had one.
    pub fn clipboard_text(&self) -> Option<String> {
        let state = self.state();
        let written = state.clipboard.as_ref()?;
        written.contents.iter().find_map(|content| match content {
            ClipContent::Text(text) => Some(text.clone()),
            _ => None,
        })
    }
}
