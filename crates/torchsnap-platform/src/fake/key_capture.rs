// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{KeyCapture, KeyCode, PlatformResult};

use super::Fake;

impl KeyCapture for Fake {
    fn begin(&self) -> PlatformResult<()> {
        self.record("KeyCapture::begin", "")?;
        self.state().capturing = true;
        Ok(())
    }
    fn end(&self) {
        self.record_infallible("KeyCapture::end", "");
        self.state().capturing = false;
    }
    fn current_key(&self) -> Option<KeyCode> {
        let state = self.state();
        state.capturing.then_some(state.captured_key).flatten()
    }
    fn key_name(&self, code: KeyCode) -> Option<&'static str> {
        self.state().key_names.get(&code).copied()
    }
}
