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
#[path = "alerts_tests.rs"]
mod tests;
