// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use crate::SystemAppearance;

use super::Unsupported;

impl SystemAppearance for Unsupported {
    fn reduce_motion(&self) -> bool {
        false
    }

    /// The setting never changes, so the callback is never called.
    fn watch_reduce_motion(&self, _on_change: Arc<dyn Fn() + Send + Sync>) {}
}

#[cfg(test)]
#[path = "appearance_tests.rs"]
mod tests;
