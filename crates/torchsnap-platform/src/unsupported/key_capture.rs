// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{KeyCapture, KeyCode, PlatformError, PlatformResult};

use super::Unsupported;

impl KeyCapture for Unsupported {
    fn begin(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "KeyCapture::begin",
        })
    }
    fn end(&self) {}
    fn current_key(&self) -> Option<KeyCode> {
        None
    }
    // TODO: name the physical keys of a Linux key capture, see
    // 01KPV9HWX9RS2HRDBJCVH1YPWP-register-the-global-shortcut-on-wayland-through-the-globalshortcuts.md.
    fn key_name(&self, _code: KeyCode) -> Option<&'static str> {
        None
    }
}
