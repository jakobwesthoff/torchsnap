// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Query Handler
//
// Sets the search query text in the launcher. The launcher then runs
// the search through its normal path, so the method returns without
// results.
//
// Future: return search results directly in the JSON-RPC
// response. This requires solving the double-search problem
// (control handler and launcher both running the search).
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct QueryHandler;

impl Handler for QueryHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let text = params.get("text").and_then(|v| v.as_str()).ok_or_else(|| {
            ControlError::InvalidState {
                message: "missing required parameter 'text' (string)".to_string(),
            }
        })?;

        host.set_query(text)?;

        Ok(serde_json::json!({ "ok": true }))
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
