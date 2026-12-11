// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's active state and activation policy, through
//! `NSApplication` on the main thread.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

use crate::AppActivation;

pub struct MacAppActivation {
    mtm: MainThreadMarker,
}

impl MacAppActivation {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }
}

impl AppActivation for MacAppActivation {
    fn deactivate_app(&self) {
        NSApplication::sharedApplication(self.mtm).deactivate();
    }

    fn app_is_active(&self) -> bool {
        NSApplication::sharedApplication(self.mtm).isActive()
    }

    fn set_regular_activation(&self, regular: bool) {
        let policy = if regular {
            NSApplicationActivationPolicy::Regular
        } else {
            NSApplicationActivationPolicy::Accessory
        };
        NSApplication::sharedApplication(self.mtm).setActivationPolicy(policy);
    }
}
