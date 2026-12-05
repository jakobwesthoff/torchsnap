// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{ForwardedLaunch, InstanceRole, PlatformError, PlatformResult, SingleInstance};

use super::Unsupported;

impl SingleInstance for Unsupported {
    fn acquire(&self) -> PlatformResult<InstanceRole> {
        Err(PlatformError::Unsupported {
            operation: "SingleInstance::acquire",
        })
    }
    fn forward(&self, _launch: &ForwardedLaunch) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "SingleInstance::forward",
        })
    }
    fn release(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "SingleInstance::release",
        })
    }
}
