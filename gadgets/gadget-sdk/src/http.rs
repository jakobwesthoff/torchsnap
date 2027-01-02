// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTTP requests from a gadget.
//!
//! A request is built with a constructor such as [`Request::get`] or
//! [`Request::post`] and its builder methods. [`fetch`] then starts it on the
//! host and waits for its outcome inside a task (`Cmd::task`, `Cmd::run`):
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
//! [`StartError::Denied`](crate::StartError::Denied).

use std::string::FromUtf8Error;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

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

    /// The body as text. The status plays no part, as `4xx` and `5xx` are
    /// answers too: check [`HttpResponse::status`] first if it matters.
    pub fn text(self) -> Result<String, FromUtf8Error> {
        String::from_utf8(self.body)
    }

    /// The body read as JSON. The status plays no part, as for
    /// [`HttpResponse::text`].
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.body)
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
        }
    }
}

wit_error! {
    mirrors wit::HttpError;
    /// Why no HTTP response came: the transport failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum HttpError {
        /// A redirect or a DNS answer led off the allowed origins or to a
        /// private address.
        Denied(why: String) => "not permitted: {why}",
        /// The connection was refused: the daemon does not listen.
        ConnectionRefused(why: String) => "connection refused: {why}",
        /// The request ran past its timeout.
        TimedOut => "the request timed out",
        /// The host name did not resolve.
        DnsFailed(why: String) => "look up the host: {why}",
        /// The TLS handshake or the certificate check failed.
        TlsFailed(why: String) => "set up the TLS connection: {why}",
        /// Another transport failure.
        Other(why: String) => "{why}",
    }
}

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

    /// A `PUT` request to `url`.
    pub fn put(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Put, url)
    }

    /// A `PATCH` request to `url`.
    pub fn patch(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Patch, url)
    }

    /// A `DELETE` request to `url`.
    pub fn delete(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Delete, url)
    }

    /// A `HEAD` request to `url`.
    pub fn head(url: impl Into<String>) -> Self {
        Self::new(HttpMethod::Head, url)
    }

    /// Send `value` as a JSON body. The request gets
    /// `Content-Type: application/json`, unless it already names a
    /// `Content-Type`. To send another one, add it with [`Request::header`]
    /// before `json`, as a header given twice is sent twice.
    pub fn json(mut self, value: &impl Serialize) -> Result<Self, serde_json::Error> {
        self.body = Some(serde_json::to_vec(value)?);
        let names_a_type = self
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
        if !names_a_type {
            self = self.header("Content-Type", "application/json");
        }
        Ok(self)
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
#[path = "http_tests.rs"]
mod tests;
