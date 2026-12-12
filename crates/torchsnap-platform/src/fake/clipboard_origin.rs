// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{ClipboardOrigin, ContentOrigin, PlatformResult};

use super::Fake;

/// The type the fake names as Torchsnap's own.
pub const FAKE_OWN_WRITE_TYPE: &str = "fake.torchsnap.own-write";

impl ClipboardOrigin for Fake {
    fn current(&self) -> PlatformResult<ContentOrigin> {
        self.record("ClipboardOrigin::current", "")?;
        Ok(self.state().clipboard_origin.clone())
    }

    fn own_write_type(&self) -> Option<&'static str> {
        Some(FAKE_OWN_WRITE_TYPE)
    }
}
