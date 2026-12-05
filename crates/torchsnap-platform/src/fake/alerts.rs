// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{Alert, Alerts, PlatformResult};

use super::Fake;

impl Alerts for Fake {
    fn show(&self, alert: &Alert) -> PlatformResult<()> {
        self.record("Alerts::show", &alert.title)?;
        self.state().alerts.push(alert.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{AlertLevel, PlatformError};

    use super::*;

    fn alert(title: &str) -> Alert {
        Alert {
            level: AlertLevel::Error,
            title: title.to_owned(),
            message: "The reason.".to_owned(),
            button: "Quit".to_owned(),
        }
    }

    #[test]
    fn the_fake_records_alerts_in_order() {
        let fake = Fake::new();
        let alerts = fake.main_thread().alerts;

        alerts.show(&alert("first")).expect("shows");
        alerts.show(&alert("second")).expect("shows");

        assert_eq!(fake.state().alerts, [alert("first"), alert("second")]);
        assert_eq!(fake.calls(), ["Alerts::show first", "Alerts::show second"]);
    }

    #[test]
    fn a_failing_fake_shows_nothing() {
        let fake = Fake::new();
        fake.fail("Alerts::show");

        let result = fake.main_thread().alerts.show(&alert("lost"));

        assert!(result.is_err());
        assert!(fake.state().alerts.is_empty());
    }

    #[test]
    fn the_unsupported_service_refuses() {
        let result = crate::MainThreadPlatform::unsupported()
            .alerts
            .show(&alert("lost"));

        assert!(matches!(
            result,
            Err(PlatformError::Unsupported {
                operation: "Alerts::show"
            })
        ));
    }
}
