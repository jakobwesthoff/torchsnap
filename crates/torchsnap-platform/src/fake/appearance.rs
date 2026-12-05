// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use crate::SystemAppearance;

use super::{Fake, ReduceMotionWatcher};

impl SystemAppearance for Fake {
    fn reduce_motion(&self) -> bool {
        self.state().reduce_motion
    }

    fn watch_reduce_motion(&self, on_change: Arc<dyn Fn() + Send + Sync>) {
        self.record_infallible("SystemAppearance::watch_reduce_motion", "");
        self.state().reduce_motion_watcher = Some(ReduceMotionWatcher(on_change));
    }
}

impl Fake {
    /// Changes the Reduce motion setting the way the system does: the
    /// answer of [`SystemAppearance::reduce_motion`] changes first, then
    /// the registered watcher is called.
    pub fn set_reduce_motion(&self, reduce_motion: bool) {
        let watcher = {
            let mut state = self.state();
            state.reduce_motion = reduce_motion;
            state
                .reduce_motion_watcher
                .as_ref()
                .map(|watcher| watcher.0.clone())
        };
        // Outside the lock: the watcher reads the setting back.
        if let Some(watcher) = watcher {
            watcher();
        }
    }
}

#[cfg(test)]
#[path = "appearance_tests.rs"]
mod tests;
