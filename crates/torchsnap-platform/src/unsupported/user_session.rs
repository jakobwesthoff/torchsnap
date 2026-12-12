// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformError, PlatformResult, UserSession};

use super::Unsupported;

impl UserSession for Unsupported {
    fn lock_screen(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "UserSession::lock_screen",
        })
    }

    fn sleep(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "UserSession::sleep",
        })
    }

    fn restart(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "UserSession::restart",
        })
    }

    fn shut_down(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "UserSession::shut_down",
        })
    }

    fn log_out(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "UserSession::log_out",
        })
    }
}
