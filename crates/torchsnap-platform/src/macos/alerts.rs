// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A modal `NSAlert`.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertStyle, NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::NSString;

use crate::{Alert, AlertLevel, Alerts, PlatformResult};

pub struct MacAlerts {
    mtm: MainThreadMarker,
}

impl MacAlerts {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }
}

fn style(level: AlertLevel) -> NSAlertStyle {
    match level {
        AlertLevel::Warning => NSAlertStyle::Warning,
        AlertLevel::Error => NSAlertStyle::Critical,
    }
}

impl Alerts for MacAlerts {
    /// The app runs as an Accessory app, which owns no key window and
    /// hides an alert behind other apps. It becomes a Regular app and is
    /// activated for the time the alert is open, then goes back.
    fn show(&self, alert: &Alert) -> PlatformResult<()> {
        let app = NSApplication::sharedApplication(self.mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        #[expect(
            deprecated,
            reason = "`activate` exists from macOS 14 only, and the app runs on older systems"
        )]
        app.activateIgnoringOtherApps(true);

        let ns_alert = NSAlert::new(self.mtm);
        ns_alert.setAlertStyle(style(alert.level));
        ns_alert.setMessageText(&NSString::from_str(&alert.title));
        ns_alert.setInformativeText(&NSString::from_str(&alert.message));
        ns_alert.addButtonWithTitle(&NSString::from_str(&alert.button));
        ns_alert.runModal();

        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_drawn_critical_and_a_warning_as_a_warning() {
        assert_eq!(style(AlertLevel::Error), NSAlertStyle::Critical);
        assert_eq!(style(AlertLevel::Warning), NSAlertStyle::Warning);
    }
}
