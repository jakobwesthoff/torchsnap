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
        let number = {
            let mut state = self.state();
            state.clipboard_watches += 1;
            let number = state.clipboard_watches;
            state
                .clipboard_watchers
                .push((number, ClipboardWatcher(on_change)));
            number
        };
        let fake = self.clone();
        Ok(WatchHandle::new(move || {
            // Taken out first: the callback may hold the last handle to
            // something that uses the fake when it goes.
            let ended = {
                let mut state = fake.state();
                let at = state
                    .clipboard_watchers
                    .iter()
                    .position(|(held, _)| *held == number);
                // A `copy` that runs holds the callbacks and reads this.
                state.stopped_clipboard_watches.insert(number);
                at.map(|at| state.clipboard_watchers.remove(at))
            };
            drop(ended);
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
    /// Another app's copy, as each running watch reports it.
    pub fn copy(&self, change: ClipboardChange) {
        // The callbacks run without the state's lock, so they may call the
        // fake.
        let mut watchers = std::mem::take(&mut self.state().clipboard_watchers);
        // As with the platform's watch, a stopped one is not called again,
        // also when it was stopped during this copy.
        for (number, watcher) in &mut watchers {
            if !self.state().stopped_clipboard_watches.contains(number) {
                (watcher.0)(change.clone());
            }
        }
        let stopped = self.state().stopped_clipboard_watches.clone();
        watchers.retain(|(number, _)| !stopped.contains(number));
        let mut state = self.state();
        watchers.append(&mut state.clipboard_watchers);
        state.clipboard_watchers = watchers;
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
