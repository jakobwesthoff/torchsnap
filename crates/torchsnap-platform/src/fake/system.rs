// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformResult, SystemInfo};

use super::Fake;

impl SystemInfo for Fake {
    fn locale(&self) -> Option<String> {
        self.state().locale.clone()
    }
    fn os_version(&self) -> PlatformResult<(u32, u32, u32)> {
        self.record("SystemInfo::os_version", "")?;
        Ok(self.state().os_version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_reports_the_version_and_locale_it_holds() {
        let fake = Fake::new();
        {
            let mut state = fake.state();
            state.os_version = (14, 6, 1);
            state.locale = Some("de-DE".to_owned());
        }

        assert_eq!(fake.os_version().expect("the fake answers"), (14, 6, 1));
        assert_eq!(fake.locale().as_deref(), Some("de-DE"));
    }

    #[test]
    fn a_failing_version_call_is_recorded_and_refused() {
        let fake = Fake::new();
        fake.state().failing.insert("SystemInfo::os_version");

        assert!(fake.os_version().is_err());
        assert_eq!(fake.state().calls, ["SystemInfo::os_version"]);
    }
}
