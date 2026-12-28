// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Hand-rolled HTTP client for the `zerotier-one` service API.
//!
//! Five endpoints (`GET /status`, `GET /network`,
//! `GET /network/{id}`, `POST /network/{id}`,
//! `DELETE /network/{id}`) — small enough that a code-gen
//! pipeline (progenitor, openapi-generator) would weigh more
//! than the hand-rolled types. Every call sets the
//! `X-ZT1-Auth` header from the `Client`'s configured token
//! and waits for the daemon inside a gadget task.

use torchsnap_gadget_sdk::http;
use torchsnap_gadget_sdk::http::HttpMethod;

use super::error::ApiError;
use super::types::Network;

/// Timeout for the list of networks, which the poll task reads
/// whenever a query finds the list stale. The daemon on localhost
/// normally answers in single-digit milliseconds; 200 ms bounds the
/// poll when the daemon hangs.
const SEARCH_TIMEOUT_MS: u32 = 200;

/// Looser timeout for mutating actions (Connect / Disconnect)
/// and the token check (`/status`). They run in tasks of their
/// own, so a longer ceiling costs the launcher nothing.
const ACTION_TIMEOUT_MS: u32 = 2_000;

const BASE_URL: &str = "http://localhost:9993";

#[derive(Clone)]
pub struct Client {
    token: String,
}

impl Client {
    pub fn new(token: String) -> Self {
        Self { token }
    }

    /// Fast-path call into the daemon with the short timeout.
    pub async fn list_networks(&self) -> Result<Vec<Network>, ApiError> {
        let body = self
            .fetch(HttpMethod::Get, "/network", None, SEARCH_TIMEOUT_MS)
            .await?;
        serde_json::from_slice(&body).map_err(|e| ApiError::MalformedResponse(e.to_string()))
    }

    /// Status of the local node. Used at enable-time to
    /// validate that the token the resolver picked is
    /// actually accepted by the daemon (HTTP 200 means
    /// "auth works"; 401/403 means
    /// [`ApiError::AuthRejected`]). An answer that is no JSON comes
    /// from another program on the port.
    pub async fn status(&self) -> Result<(), ApiError> {
        let body = self
            .fetch(HttpMethod::Get, "/status", None, ACTION_TIMEOUT_MS)
            .await?;
        serde_json::from_slice::<serde::de::IgnoredAny>(&body)
            .map(|_| ())
            .map_err(|e| ApiError::MalformedResponse(e.to_string()))
    }

    /// Join a network. Empty body — the daemon picks defaults
    /// based on the network's controller config. Idempotent
    /// from the daemon's perspective: same call works for
    /// "first join" and "re-Connect to a previously-known
    /// network".
    pub async fn join_network(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/network/{id}");
        // Empty JSON object is the canonical "use defaults" body.
        let body: Vec<u8> = b"{}".to_vec();
        self.fetch(HttpMethod::Post, &path, Some(body), ACTION_TIMEOUT_MS)
            .await?;
        Ok(())
    }

    /// Leave a network. The daemon drops its membership and
    /// removes the network from `GET /network`; the gadget
    /// keeps its history row (downgrades to "Stored").
    pub async fn leave_network(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/network/{id}");
        self.fetch(HttpMethod::Delete, &path, None, ACTION_TIMEOUT_MS)
            .await?;
        Ok(())
    }

    async fn fetch(
        &self,
        method: HttpMethod,
        path: &str,
        body: Option<Vec<u8>>,
        timeout_ms: u32,
    ) -> Result<Vec<u8>, ApiError> {
        let url = format!("{BASE_URL}{path}");
        let mut headers = vec![("X-ZT1-Auth".to_string(), self.token.clone())];
        if body.is_some() {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }
        let mut request = http::Request::new(method, url)
            .timeout(std::time::Duration::from_millis(u64::from(timeout_ms)));
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        let response = http::fetch(request).await.map_err(ApiError::from_request)?;

        match response.status {
            200..=299 => Ok(response.body),
            401 | 403 => Err(ApiError::AuthRejected),
            status => Err(ApiError::HttpStatus {
                status,
                body: String::from_utf8_lossy(&response.body).to_string(),
            }),
        }
    }
}
