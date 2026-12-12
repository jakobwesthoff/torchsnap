// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformResult, UserSession};

use super::Fake;

impl UserSession for Fake {
    fn lock_screen(&self) -> PlatformResult<()> {
        self.record("UserSession::lock_screen", "")
    }

    fn sleep(&self) -> PlatformResult<()> {
        self.record("UserSession::sleep", "")
    }

    fn restart(&self) -> PlatformResult<()> {
        self.record("UserSession::restart", "")
    }

    fn shut_down(&self) -> PlatformResult<()> {
        self.record("UserSession::shut_down", "")
    }

    fn log_out(&self) -> PlatformResult<()> {
        self.record("UserSession::log_out", "")
    }
}
