// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::SystemAppearance;

use super::Fake;

impl SystemAppearance for Fake {
    fn reduce_motion(&self) -> bool {
        self.state().reduce_motion
    }
}
