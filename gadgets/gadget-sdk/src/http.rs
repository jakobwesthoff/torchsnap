// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTTP requests from a gadget.
//!
//! A request is built with [`Request::get`] or [`Request::post`] and its
//! builder methods, and [`fetch`] starts it on the host and waits for its
//! outcome inside a task (`Cmd::task`, `Cmd::run`):
//!
//! ```ignore
//! use std::time::Duration;
//! use torchsnap_gadget_sdk::http::{self, Request};
//!
//! let response = http::fetch(
//!     Request::get("https://api.example.com/status")
//!         .header("accept", "application/json")
//!         .timeout(Duration::from_secs(5)),
//! )
//! .await?;
//! ```
//!
//! The host checks the manifest's `[permissions.http]` origins when the
//! request starts, so a refused origin is a
//! [`RequestError::Rejected`] holding
//! [`StartError::PermissionDenied`](crate::StartError::PermissionDenied).

use std::time::Duration;

pub use crate::torchsnap::host::http::{HttpError, HttpMethod, HttpResponse};

use crate::executor::{RequestError, awaited, settled};
use crate::imports::http;
use crate::torchsnap::host::http::HttpRequest;

impl HttpResponse {
    /// A response with `status` and `body` and no headers, for a test that
    /// answers a request.
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            props: Vec::new(),
        }
    }
}

/// An HTTP request to send. Each builder method returns the request, so
/// calls chain.
#[derive(Debug, Clone)]
pub struct Request {
    url: String,
    method: HttpMethod,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
    max_body_bytes: Option<u64>,
    insecure_tls: bool,
}

impl Request {
    /// A request with `method` to `url`, with no headers or body.
    pub fn new(method: HttpMethod, url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            method,
            headers: Vec::new(),
            body: None,
            timeout: None,
            max_body_bytes: None,
            insecure_tls: false,
        }
    }

    /// A `GET` request to `url`.
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Get, url)
    }

    /// A `POST` request to `url`.
    pub fn post(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Post, url)
    }

    /// Add a header. Repeated names are all sent.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Send `body` with the request.
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Give up after `timeout`. Without one the host's default applies.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Fail a response whose body is larger than `bytes`. The host's own
    /// ceiling applies when this is not set or is larger.
    pub fn max_body_bytes(mut self, bytes: u64) -> Self {
        self.max_body_bytes = Some(bytes);
        self
    }

    /// Skip the check of the server's TLS certificate, for a local daemon
    /// that ships a self-signed one (Docker over TLS, k3s). The origin list
    /// of the manifest still decides which endpoint the gadget reaches.
    pub fn insecure_tls(mut self, insecure: bool) -> Self {
        self.insecure_tls = insecure;
        self
    }

    /// The request as the host reads it.
    fn into_wit(self) -> HttpRequest {
        HttpRequest {
            url: self.url,
            method: self.method,
            headers: self.headers,
            body: self.body,
            timeout_ms: self
                .timeout
                .map(|timeout| u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX)),
            max_body_bytes: self.max_body_bytes,
            insecure_tls: self.insecure_tls,
            props: Vec::new(),
        }
    }
}

/// Send `request` and wait for the response. The wait ends when the host
/// delivers the response, and dropping the future first cancels the
/// request.
pub async fn fetch(request: Request) -> Result<HttpResponse, RequestError<HttpError>> {
    let started = http::start(&request.into_wit());
    settled(awaited::<Result<HttpResponse, HttpError>>(started).await)
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HttpError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_http_builder_fills_every_field() {
        let wit = Request::post("https://a.test/x")
            .header("accept", "text/plain")
            .header("x-two", "2")
            .body(b"payload".to_vec())
            .timeout(Duration::from_millis(1500))
            .max_body_bytes(4096)
            .insecure_tls(true)
            .into_wit();

        assert_eq!(wit.url, "https://a.test/x");
        assert!(matches!(wit.method, HttpMethod::Post));
        assert_eq!(
            wit.headers,
            [
                ("accept".to_owned(), "text/plain".to_owned()),
                ("x-two".to_owned(), "2".to_owned())
            ]
        );
        assert_eq!(wit.body.as_deref(), Some(&b"payload"[..]));
        assert_eq!(wit.timeout_ms, Some(1500));
        assert_eq!(wit.max_body_bytes, Some(4096));
        assert!(wit.insecure_tls);
    }

    #[test]
    fn a_plain_request_leaves_the_optional_fields_to_the_host() {
        let wit = Request::get("https://a.test/").into_wit();

        assert!(matches!(wit.method, HttpMethod::Get));
        assert!(wit.headers.is_empty());
        assert_eq!(wit.body, None);
        assert_eq!(wit.timeout_ms, None);
        assert_eq!(wit.max_body_bytes, None);
        assert!(
            !wit.insecure_tls,
            "TLS is checked unless the gadget says not"
        );
    }

    #[test]
    fn a_timeout_beyond_the_wire_range_is_the_largest_one() {
        let wit = Request::get("https://a.test/")
            .timeout(Duration::from_secs(u64::MAX / 1000))
            .into_wit();
        assert_eq!(wit.timeout_ms, Some(u32::MAX));
    }

    #[test]
    fn a_response_for_a_test_is_built_from_a_status_and_a_body() {
        let response = HttpResponse::new(503, "down");
        assert_eq!(response.status, 503);
        assert_eq!(response.body, b"down");
        assert!(response.headers.is_empty());
        assert!(response.props.is_empty());
    }
}
