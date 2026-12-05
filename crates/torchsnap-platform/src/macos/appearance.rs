// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The accessibility settings the theme follows.

use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol};

use crate::SystemAppearance;

/// Reads the accessibility settings and watches them for changes.
#[derive(Default)]
pub struct MacAppearance {
    observer: Mutex<Option<Observer>>,
}

impl MacAppearance {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SystemAppearance for MacAppearance {
    /// Read on every call, so a change made while the app runs shows.
    fn reduce_motion(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    fn watch_reduce_motion(&self, on_change: Arc<dyn Fn() + Send + Sync>) {
        let observer = Observer::on_workspace_center(on_change);
        // A panic while the lock is held cannot leave a half-written
        // observer behind, so a poisoned lock is still usable.
        let mut slot = self
            .observer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Dropping the old observer removes it before the new one counts.
        *slot = Some(observer);
    }
}

/// A registration with the workspace's notification center, removed again
/// when it is dropped.
struct Observer {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

// SAFETY: the token is an opaque object that is only retained, released
// and handed back to `removeObserver:`, which may be called from any
// thread. The center is `Send` and `Sync` in objc2.
unsafe impl Send for Observer {}

impl Observer {
    /// Calls `on_change` when AppKit posts that an accessibility display
    /// option changed. Reduce motion is one of those options, so the
    /// notification also fires for the others; the receiver reads the
    /// setting itself.
    fn on_workspace_center(on_change: Arc<dyn Fn() + Send + Sync>) -> Self {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let block = RcBlock::new(move |_notification| {
            log::debug!("the system's accessibility display options changed");
            on_change();
        });
        // SAFETY: the name is AppKit's own constant. No object filter and
        // no queue are given, so the block runs on the posting thread. It
        // captures only an `Arc<dyn Fn() + Send + Sync>`, so it is
        // sendable.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
                None,
                &block,
            )
        };
        Self { center, token }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: the token is the one this center returned for the
        // registration, and it is removed once.
        unsafe { self.center.removeObserver(self.token.as_ref()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The answer depends on the machine's settings, so the test pins only
    // that the call reaches AppKit and returns off the main thread too.
    #[test]
    fn the_setting_is_readable_from_a_test_thread() {
        let _ = MacAppearance::new().reduce_motion();
    }
}
