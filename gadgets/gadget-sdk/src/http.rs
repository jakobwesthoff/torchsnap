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

use std::fmt;

use crate::executor::{RequestError, awaited, settled};
use crate::imports::http;
use crate::torchsnap::host::http as wit;

/// An HTTP method. The common ones are named; `Other` carries any other
/// (WebDAV, say).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Other(String),
}

impl From<HttpMethod> for wit::HttpMethod {
    fn from(method: HttpMethod) -> Self {
        match method {
            HttpMethod::Get => Self::Get,
            HttpMethod::Post => Self::Post,
            HttpMethod::Put => Self::Put,
            HttpMethod::Patch => Self::Patch,
            HttpMethod::Delete => Self::Delete,
            HttpMethod::Head => Self::Head,
            HttpMethod::Other(name) => Self::Other(name),
        }
    }
}

impl From<wit::HttpMethod> for HttpMethod {
    fn from(method: wit::HttpMethod) -> Self {
        match method {
            wit::HttpMethod::Get => Self::Get,
            wit::HttpMethod::Post => Self::Post,
            wit::HttpMethod::Put => Self::Put,
            wit::HttpMethod::Patch => Self::Patch,
            wit::HttpMethod::Delete => Self::Delete,
            wit::HttpMethod::Head => Self::Head,
            wit::HttpMethod::Other(name) => Self::Other(name),
        }
    }
}

/// The response of a request. Status `100` to `599` is a response:
/// `4xx` and `5xx` are answers, not errors.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// A response with `status` and `body` and no headers, for a test that
    /// answers a request.
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    /// The response with one more header.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

impl From<wit::HttpResponse> for HttpResponse {
    fn from(response: wit::HttpResponse) -> Self {
        Self {
            status: response.status,
            headers: response.headers,
            body: response.body,
        }
    }
}

impl From<HttpResponse> for wit::HttpResponse {
    fn from(response: HttpResponse) -> Self {
        Self {
            status: response.status,
            headers: response.headers,
            body: response.body,
            props: Vec::new(),
        }
    }
}

/// Why no HTTP response came: the transport failed.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// A redirect or a DNS answer led off the allowed origins or to a
    /// private address.
    PermissionDenied(String),
    /// The connection was refused: the daemon does not listen.
    ConnectionRefused(String),
    /// The request ran past its timeout.
    Timeout,
    /// The host name did not resolve.
    DnsFailed(String),
    /// The TLS handshake or the certificate check failed.
    TlsFailed(String),
    /// Another transport failure.
    Other(String),
}

impl From<wit::HttpError> for HttpError {
    fn from(error: wit::HttpError) -> Self {
        match error {
            wit::HttpError::PermissionDenied(why) => Self::PermissionDenied(why),
            wit::HttpError::ConnectionRefused(why) => Self::ConnectionRefused(why),
            wit::HttpError::Timeout => Self::Timeout,
            wit::HttpError::DnsFailed(why) => Self::DnsFailed(why),
            wit::HttpError::TlsFailed(why) => Self::TlsFailed(why),
            wit::HttpError::Other(why) => Self::Other(why),
        }
    }
}

impl From<HttpError> for wit::HttpError {
    fn from(error: HttpError) -> Self {
        match error {
            HttpError::PermissionDenied(why) => Self::PermissionDenied(why),
            HttpError::ConnectionRefused(why) => Self::ConnectionRefused(why),
            HttpError::Timeout => Self::Timeout,
            HttpError::DnsFailed(why) => Self::DnsFailed(why),
            HttpError::TlsFailed(why) => Self::TlsFailed(why),
            HttpError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied(why) => write!(f, "not permitted: {why}"),
            Self::ConnectionRefused(why) => write!(f, "connection refused: {why}"),
            Self::Timeout => f.write_str("the request timed out"),
            Self::DnsFailed(why) => write!(f, "dns failed: {why}"),
            Self::TlsFailed(why) => write!(f, "tls failed: {why}"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for HttpError {}

/// An HTTP request to send. Each builder method returns the request, so
/// calls chain.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub url: String,
    pub method: HttpMethod,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<Duration>,
    pub max_body_bytes: Option<u64>,
    pub insecure_tls: bool,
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
    fn into_wit(self) -> wit::HttpRequest {
        wit::HttpRequest {
            url: self.url,
            method: self.method.into(),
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

impl From<wit::HttpRequest> for Request {
    fn from(request: wit::HttpRequest) -> Self {
        Self {
            url: request.url,
            method: request.method.into(),
            headers: request.headers,
            body: request.body,
            timeout: request
                .timeout_ms
                .map(|millis| Duration::from_millis(u64::from(millis))),
            max_body_bytes: request.max_body_bytes,
            insecure_tls: request.insecure_tls,
        }
    }
}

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
        assert!(matches!(wit.method, wit::HttpMethod::Post));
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
        assert!(wit.props.is_empty(), "the builder sends no properties");
    }

    #[test]
    fn a_plain_request_leaves_the_optional_fields_to_the_host() {
        let wit = Request::get("https://a.test/").into_wit();

        assert!(matches!(wit.method, wit::HttpMethod::Get));
        assert!(wit.props.is_empty());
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
        let wit = wit::HttpResponse::from(response.header("etag", "x"));
        assert_eq!(wit.headers, [("etag".to_owned(), "x".to_owned())]);
        assert!(
            wit.props.is_empty(),
            "the host record carries no properties"
        );
    }

    #[test]
    fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
        let cases = [
            (
                wit::HttpError::PermissionDenied("a".into()),
                HttpError::PermissionDenied("a".into()),
            ),
            (
                wit::HttpError::ConnectionRefused("b".into()),
                HttpError::ConnectionRefused("b".into()),
            ),
            (wit::HttpError::Timeout, HttpError::Timeout),
            (
                wit::HttpError::DnsFailed("c".into()),
                HttpError::DnsFailed("c".into()),
            ),
            (
                wit::HttpError::TlsFailed("d".into()),
                HttpError::TlsFailed("d".into()),
            ),
            (
                wit::HttpError::Other("e".into()),
                HttpError::Other("e".into()),
            ),
        ];
        for (host, ours) in cases {
            assert_eq!(HttpError::from(host), ours.clone());
            assert_eq!(HttpError::from(wit::HttpError::from(ours.clone())), ours);
        }
    }

    #[test]
    fn a_method_converts_both_ways_and_a_request_reads_back_from_the_host_record() {
        for method in [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
            HttpMethod::Head,
            HttpMethod::Other("PROPFIND".into()),
        ] {
            assert_eq!(
                HttpMethod::from(wit::HttpMethod::from(method.clone())),
                method
            );
        }
        let request = Request::post("https://a.test/")
            .header("a", "b")
            .body("x")
            .timeout(Duration::from_millis(1500))
            .max_body_bytes(9)
            .insecure_tls(true);
        assert_eq!(Request::from(request.clone().into_wit()), request);
    }

    #[test]
    fn a_failure_says_what_went_wrong() {
        assert_eq!(HttpError::Timeout.to_string(), "the request timed out");
        assert_eq!(
            HttpError::ConnectionRefused("down".into()).to_string(),
            "connection refused: down"
        );
    }
}
