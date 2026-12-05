// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Windows Handler
//
// Lists every kind of window the host has, open or not, sorted by label,
// with its title, whether it is open and whether it has focus.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct WindowsHandler;

impl Handler for WindowsHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        // The order is part of the API, so it is fixed here for every host
        // instead of left to the order a host happens to enumerate in.
        let mut windows = host.windows();
        windows.sort_by(|a, b| a.label.cmp(&b.label));
        Ok(serde_json::json!({ "windows": windows }))
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
