// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The accessibility settings the theme follows.

use objc2_app_kit::NSWorkspace;

use crate::SystemAppearance;

pub struct MacAppearance;

impl SystemAppearance for MacAppearance {
    /// Read on every call, so a change made while the app runs shows.
    fn reduce_motion(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The answer depends on the machine's settings, so the test pins only
    // that the call reaches AppKit and returns off the main thread too.
    #[test]
    fn the_setting_is_readable_from_a_test_thread() {
        let _ = MacAppearance.reduce_motion();
    }
}
