// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{ForwardedLaunch, InstanceRole, PlatformResult, SingleInstance};

use super::Fake;

impl SingleInstance for Fake {
    fn acquire(&self) -> PlatformResult<InstanceRole> {
        self.record("SingleInstance::acquire", "")?;
        Ok(self.state().instance_role)
    }
    fn forward(&self, launch: &ForwardedLaunch) -> PlatformResult<()> {
        self.record("SingleInstance::forward", format!("{:?}", launch.args))
    }
    fn release(&self) -> PlatformResult<()> {
        self.record("SingleInstance::release", "")
    }
}
