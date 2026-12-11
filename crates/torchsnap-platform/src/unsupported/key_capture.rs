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
    // 01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md.
    fn key_name(&self, _code: KeyCode) -> Option<&'static str> {
        None
    }
}
