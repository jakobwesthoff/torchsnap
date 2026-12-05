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
mod tests {
    use serde_json::json;

    use super::*;
    use crate::control::host::testing::MockControlHost;

    #[test]
    fn query_hands_the_text_to_the_host() {
        let host = MockControlHost::default();

        let result = QueryHandler
            .handle(json!({"text": "firefox"}), &host)
            .expect("query succeeds");

        assert_eq!(result, json!({"ok": true}));
        assert_eq!(host.calls(), vec!["set_query firefox"]);
    }

    #[test]
    fn query_without_text_sends_nothing() {
        let host = MockControlHost::default();

        for params in [json!({}), Value::Null, json!({"text": 5})] {
            let error = QueryHandler
                .handle(params, &host)
                .expect_err("text is required");

            assert_eq!(error.code(), -1);
            assert_eq!(
                error.message(),
                "missing required parameter 'text' (string)"
            );
        }
        assert!(host.calls().is_empty());
    }

    #[test]
    fn a_host_that_cannot_take_the_query_fails_the_method() {
        let host = MockControlHost::default();
        *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::InvalidState {
            message: "launcher frontend is not connected".to_string(),
        });

        let error = QueryHandler
            .handle(json!({"text": "firefox"}), &host)
            .expect_err("no frontend");

        assert_eq!(error.code(), -1);
        assert_eq!(error.message(), "launcher frontend is not connected");
    }
}
