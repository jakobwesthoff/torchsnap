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
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn the_watcher_is_never_called_and_the_setting_stays_off() {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        Unsupported.watch_reduce_motion(Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!Unsupported.reduce_motion());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
