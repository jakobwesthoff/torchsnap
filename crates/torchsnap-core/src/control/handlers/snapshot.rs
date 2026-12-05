// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Snapshot Handler
//
// Reports what the launcher shows (query, results, selection,
// gadget views, content visibility, input focus). Unlike `status`,
// the answer can take a moment, as the host may have to ask the
// main thread.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct SnapshotHandler;

impl Handler for SnapshotHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let snapshot = host.snapshot()?;
        Ok(serde_json::to_value(snapshot).expect("a launcher snapshot serializes"))
    }
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
