// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// HTTP Client
//
// Driver-hiding wrapper around reqwest. The public API is
// entirely synchronous — internally it uses an async
// reqwest::Client and bridges to sync via
// `crate::runtime::handle().block_on()`.
//
// reqwest::blocking::Client is deliberately avoided because
// it panics when used inside a tokio runtime, which is where
// both `spawn_blocking` (native gadgets) and future WASM host
// functions execute.
//
// The response type wraps a live reqwest stream. Body data is
// read lazily via `read_chunk()`, allowing callers to process
// data incrementally and abort early when they have enough.
// Convenience methods like `bytes()`, `text()`, and `json()`
// consume the full stream for the common one-shot case.
//
// All public types use owned, primitive data (u16, String,
// Vec<u8>) so they can be mapped 1:1 onto WIT records and
// resources when WASM gadget support is added.
// =========================================================

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::error::Cause;

// =========================================================
// Default Configuration
// =========================================================

pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// No size limit by default. Callers opt into limits per-gadget
/// or per-request via `HttpBuilder::max_size` or
/// `RequestBuilder::max_size`.
const DEFAULT_MAX_SIZE: u64 = u64::MAX;

/// Realistic Chrome-on-macOS user agent string. `Torchsnap/0.1`
/// is appended in the product token extension position, where
/// real browsers list extra engines and extensions. This avoids
/// triggering bot detection on sites that inspect the UA string.
const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36 Torchsnap/0.1";

// =========================================================
// Http — the client handle
// =========================================================

/// Per-gadget HTTP client with configurable defaults.
///
/// Wraps a `reqwest::Client` (which is internally `Arc`-based,
/// so cloning `Http` is cheap). Each gadget constructs its own
/// instance in `enable()`, matching the `SqlStorage` ownership
/// pattern.
pub struct Http {
    client: reqwest::Client,
    default_timeout: Duration,
    default_max_size: u64,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    /// Create a client with default configuration (30s timeout,
    /// no size limit, Chrome-like user agent).
    pub fn new() -> Self {
        Self::builder()
            .build()
            .expect("default Http configuration is valid")
    }

    /// Start building a client with custom defaults.
    pub fn builder() -> HttpBuilder {
        HttpBuilder {
            timeout: DEFAULT_TIMEOUT,
            max_size: DEFAULT_MAX_SIZE,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            accept_invalid_certs: false,
            redirect_check: None,
            resolver: None,
        }
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.request(reqwest::Method::GET, url)
    }

    // Verb-complete surface alongside `get` above; not every verb has an
    // in-repo caller.
    #[allow(dead_code)]
    pub fn post(&self, url: &str) -> RequestBuilder {
        self.request(reqwest::Method::POST, url)
    }

    #[allow(dead_code)]
    pub fn put(&self, url: &str) -> RequestBuilder {
        self.request(reqwest::Method::PUT, url)
    }

    #[allow(dead_code)]
    pub fn patch(&self, url: &str) -> RequestBuilder {
        self.request(reqwest::Method::PATCH, url)
    }

    #[allow(dead_code)]
    pub fn delete(&self, url: &str) -> RequestBuilder {
        self.request(reqwest::Method::DELETE, url)
    }

    /// Build a request with an arbitrary HTTP method.
    pub fn request(&self, method: reqwest::Method, url: &str) -> RequestBuilder {
        RequestBuilder {
            client: self.client.clone(),
            method,
            url: url.to_string(),
            headers: Vec::new(),
            body: None,
            timeout: None,
            max_size: None,
            default_timeout: self.default_timeout,
            default_max_size: self.default_max_size,
        }
    }
}

// =========================================================
// HttpBuilder — construct Http with custom defaults
// =========================================================

/// Decides whether a redirect is followed: called with the URL it leads
/// to and the URL that answered with it. An error ends the request and
/// stays among the sources of its error.
pub(crate) type HopCheck =
    Arc<dyn Fn(&url::Url, Option<&url::Url>) -> Result<(), Cause> + Send + Sync>;

/// Builder for configuring an `Http` client before use.
pub struct HttpBuilder {
    timeout: Duration,
    max_size: u64,
    user_agent: String,
    accept_invalid_certs: bool,
    redirect_check: Option<HopCheck>,
    resolver: Option<super::GuardedResolver>,
}

impl HttpBuilder {
    /// Set the default request timeout. Individual requests can
    /// override this via `RequestBuilder::timeout`.
    pub fn default_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Set the default maximum response body size in bytes.
    /// Individual requests can override via
    /// `RequestBuilder::max_size`.
    pub fn max_size(mut self, bytes: u64) -> Self {
        self.max_size = bytes;
        self
    }

    /// Set the User-Agent header for all requests.
    // Sibling of `default_timeout`, `max_size`, and `accept_invalid_certs`
    // above and below; exercised only by this module's tests, which build
    // a client with a custom user agent to assert on outgoing headers.
    #[allow(dead_code)]
    pub fn user_agent(mut self, ua: &str) -> Self {
        self.user_agent = ua.to_string();
        self
    }

    /// Disable TLS certificate verification on the underlying
    /// reqwest client. Used to construct a parallel "insecure"
    /// client for gadgets that need to talk to local daemons
    /// shipped with self-signed certificates (e.g. Docker over
    /// TLS, k3s API server).
    pub fn accept_invalid_certs(mut self, accept: bool) -> Self {
        self.accept_invalid_certs = accept;
        self
    }

    /// Check every redirect with `check` before it is followed. reqwest's
    /// own limit of 10 redirects still applies to the ones it lets pass.
    pub(crate) fn redirect_check(mut self, check: HopCheck) -> Self {
        self.redirect_check = Some(check);
        self
    }

    /// Resolve names through `resolver`, which hands out only the
    /// addresses a request may connect to. Turns proxies off: through a
    /// proxy the proxy resolves the target, and the check could not hold
    /// for the address the request reaches.
    pub(crate) fn guarded_resolver(mut self, resolver: super::GuardedResolver) -> Self {
        self.resolver = Some(resolver);
        self
    }

    /// Build the `Http` client. Fails if the underlying reqwest
    /// client cannot be constructed (e.g. invalid TLS config).
    pub fn build(self) -> Result<Http> {
        let mut builder = reqwest::Client::builder()
            .user_agent(&self.user_agent)
            .danger_accept_invalid_certs(self.accept_invalid_certs);

        if let Some(check) = self.redirect_check {
            let limit = reqwest::redirect::Policy::default();
            builder = builder.redirect(reqwest::redirect::Policy::custom(
                move |attempt| match check(attempt.url(), attempt.previous().last()) {
                    Ok(()) => limit.redirect(attempt),
                    Err(refusal) => attempt.error(refusal),
                },
            ));
        }

        if let Some(resolver) = self.resolver {
            builder = builder.dns_resolver(resolver).no_proxy();
        }

        let client = builder.build().context("build HTTP client")?;

        Ok(Http {
            client,
            default_timeout: self.timeout,
            default_max_size: self.max_size,
        })
    }
}

// =========================================================
// RequestBuilder — configure a single request
// =========================================================

/// Builder for a single HTTP request. Obtained from `Http::get`,
/// `Http::post`, etc. The builder accumulates configuration and
/// executes the request on `send()`.
///
/// On the WASM boundary this flattens to a `request-options`
/// record — the builder pattern is Rust-side ergonomics only.
pub struct RequestBuilder {
    client: reqwest::Client,
    method: reqwest::Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
    max_size: Option<u64>,
    default_timeout: Duration,
    default_max_size: u64,
}

impl RequestBuilder {
    /// Add a request header. Can be called multiple times for
    /// multiple headers (or duplicate header names).
    pub fn header(mut self, key: &str, value: &str) -> Self {
        self.headers.push((key.to_string(), value.to_string()));
        self
    }

    /// Set the request body to a JSON-serialized value. Also sets
    /// the `Content-Type` header to `application/json`.
    ///
    /// This is a Rust convenience — on the WIT boundary, callers
    /// serialize to bytes themselves and pass raw body data.
    // Sibling of `body` below, which in-repo callers use to set raw byte
    // bodies; this typed convenience is exercised only by this module's
    // tests.
    #[allow(dead_code)]
    pub fn json<T: serde::Serialize>(mut self, body: &T) -> Result<Self> {
        let bytes = serde_json::to_vec(body).context("serialize request body to JSON")?;
        self.body = Some(bytes);
        self.headers
            .push(("Content-Type".to_string(), "application/json".to_string()));
        Ok(self)
    }

    /// Set a raw byte body for the request.
    pub fn body(mut self, bytes: Vec<u8>) -> Self {
        self.body = Some(bytes);
        self
    }

    /// Override the timeout for this specific request.
    pub fn timeout(mut self, duration: Duration) -> Self {
        self.timeout = Some(duration);
        self
    }

    /// Override the maximum response body size for this request.
    pub fn max_size(mut self, bytes: u64) -> Self {
        self.max_size = Some(bytes);
        self
    }

    /// Execute the request and return a streaming response.
    ///
    /// Blocks the calling thread on the host runtime; see
    /// `send_async` for the request itself. Callers may be on the
    /// main thread, Tokio `spawn_blocking` threads or other
    /// non-runtime contexts, which is why the explicit runtime
    /// handle is used.
    pub fn send(self) -> Result<HttpResponse> {
        crate::runtime::handle().block_on(self.send_async())
    }

    /// Execute the request and return a streaming response.
    ///
    /// This initiates the HTTP request, reads the status and
    /// headers, and checks Content-Length against the max size
    /// limit (rejecting early if the server advertises a body
    /// larger than allowed). The response body is not read yet —
    /// use `read_chunk()`, `bytes()`, `text()`, or `json()` on
    /// the returned `HttpResponse` to consume it.
    ///
    /// Dropping the future cancels the request and closes the
    /// connection.
    pub async fn send_async(self) -> Result<HttpResponse> {
        let timeout = self.timeout.unwrap_or(self.default_timeout);
        let max_size = self.max_size.unwrap_or(self.default_max_size);

        // Build the reqwest request with all accumulated options.
        let mut request = self.client.request(self.method, &self.url);
        request = request.timeout(timeout);

        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        if let Some(body) = self.body {
            request = request.body(body);
        }

        let response = request.send().await.context("send HTTP request")?;

        let status = response.status().as_u16();

        // Materialize response headers into owned pairs. HTTP
        // allows duplicate header names (e.g. Set-Cookie), so we
        // use a Vec rather than a HashMap.
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or("").to_string(),
                )
            })
            .collect();

        // Early reject if Content-Length exceeds the size limit,
        // before reading any body bytes.
        if let Some(content_length) = response.content_length()
            && content_length > max_size
        {
            bail!(
                "response Content-Length ({content_length} bytes) exceeds \
                     max size limit ({max_size} bytes)"
            );
        }

        Ok(HttpResponse {
            status,
            headers,
            inner: Some(response),
            buffer: Vec::new(),
            max_size,
        })
    }
}

// =========================================================
// HttpResponse — streaming response with lazy body consumption
// =========================================================

/// An HTTP response with a lazily-consumed body stream.
///
/// After `send()`, the status and headers are immediately
/// available. The body is read incrementally via `read_chunk()`,
/// or all at once via `bytes()` / `text()` / `json()`.
///
/// On the WASM boundary this maps to a WIT resource — the guest
/// drives the read loop, and `abort()` lets it stop early without
/// downloading the full response.
pub struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    /// The live reqwest response stream. Set to `None` after the
    /// stream is fully consumed or aborted.
    inner: Option<reqwest::Response>,
    /// Running buffer of all chunks read so far.
    buffer: Vec<u8>,
    max_size: u64,
}

impl HttpResponse {
    // ---------------------------------------------------------
    // Metadata — available immediately after send()
    // ---------------------------------------------------------

    /// HTTP status code (e.g. 200, 404).
    pub fn status(&self) -> u16 {
        self.status
    }

    /// All response headers as name-value pairs. Duplicate header
    /// names are preserved as separate entries.
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// Look up the first header matching `name` (case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        let lower = name.to_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| k.to_lowercase() == lower)
            .map(|(_, v)| v.as_str())
    }

    // ---------------------------------------------------------
    // Incremental consumption
    // ---------------------------------------------------------

    /// Read the next network chunk from the response body.
    ///
    /// Returns `Ok(Some(chunk))` for each chunk of data received,
    /// `Ok(None)` when the body is fully consumed, or an error if
    /// the running total exceeds `max_size`.
    ///
    /// Each chunk is also appended to the internal buffer,
    /// accessible via `accumulated()`.
    pub fn read_chunk(&mut self) -> Result<Option<Vec<u8>>> {
        crate::runtime::handle().block_on(self.read_chunk_async())
    }

    /// The awaiting form of `read_chunk`. Dropping the future while
    /// it waits for a chunk drops the response and closes the
    /// connection.
    pub async fn read_chunk_async(&mut self) -> Result<Option<Vec<u8>>> {
        // The response moves out while the chunk is awaited and
        // goes back only on success, so every error and the end of
        // the body leave the stream closed.
        let Some(mut response) = self.inner.take() else {
            return Ok(None);
        };

        match response.chunk().await {
            Ok(Some(data)) => {
                let new_total = self.buffer.len() + data.len();
                if new_total as u64 > self.max_size {
                    // Dropping the response closes the connection.
                    bail!(
                        "response body ({new_total} bytes so far) exceeds \
                         max size limit ({} bytes)",
                        self.max_size
                    );
                }

                let chunk = data.to_vec();
                self.buffer.extend_from_slice(&chunk);
                self.inner = Some(response);
                Ok(Some(chunk))
            }
            Ok(None) => Ok(None),
            Err(e) => Err(e).context("read response chunk"),
        }
    }

    /// Everything downloaded so far, across all prior `read_chunk()`
    /// calls. This is a view into the internal buffer, not a new
    /// allocation.
    pub fn accumulated(&self) -> &[u8] {
        &self.buffer
    }

    /// Close the connection and stop transferring data. After
    /// calling this, `read_chunk()` will return `Ok(None)` and the
    /// accumulated buffer remains available.
    pub fn abort(&mut self) {
        // Dropping the reqwest::Response closes the connection.
        self.inner = None;
    }

    // ---------------------------------------------------------
    // Full consumption — read all remaining data
    // ---------------------------------------------------------

    /// Read all remaining body data and return it as bytes.
    ///
    /// If `read_chunk()` was called before this, the returned
    /// `Vec` includes those earlier chunks too.
    pub fn bytes(&mut self) -> Result<Vec<u8>> {
        crate::runtime::handle().block_on(self.bytes_async())
    }

    /// The awaiting form of `bytes`.
    pub async fn bytes_async(&mut self) -> Result<Vec<u8>> {
        // No context here: `read_chunk_async` names the failed step, and a
        // gadget sees only the outer message, so a second layer would hide
        // the size-limit sentence from it.
        while self.read_chunk_async().await?.is_some() {}
        Ok(std::mem::take(&mut self.buffer))
    }

    /// Read all remaining body data and decode as UTF-8 text.
    // Sibling of `bytes` above, which `website_metadata::fetch` calls for
    // the raw-bytes case; no in-repo caller needs the text-decoded form.
    #[allow(dead_code)]
    pub fn text(&mut self) -> Result<String> {
        let bytes = self.bytes()?;
        String::from_utf8(bytes).context("decode response body as UTF-8")
    }

    /// Read all remaining body data and deserialize as JSON.
    ///
    /// This is a Rust convenience method — on the WIT boundary,
    /// the guest receives raw bytes and deserializes on its side.
    // Sibling of `bytes` above and `text` above; no in-repo caller needs
    // the JSON-deserialized form.
    #[allow(dead_code)]
    pub fn json<T: serde::de::DeserializeOwned>(&mut self) -> Result<T> {
        let bytes = self.bytes()?;
        serde_json::from_slice(&bytes).context("deserialize response body as JSON")
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_creates_client_with_defaults() {
        let http = Http::new();
        assert_eq!(http.default_timeout, DEFAULT_TIMEOUT);
        assert_eq!(http.default_max_size, DEFAULT_MAX_SIZE);
    }

    #[test]
    fn builder_overrides_defaults() {
        let http = Http::builder()
            .default_timeout(Duration::from_secs(10))
            .max_size(1024)
            .user_agent("custom-agent/1.0")
            .build()
            .expect("build custom Http");

        assert_eq!(http.default_timeout, Duration::from_secs(10));
        assert_eq!(http.default_max_size, 1024);
    }

    #[test]
    fn request_builder_accumulates_headers() {
        let http = Http::new();
        let req = http
            .get("https://example.com")
            .header("Accept", "text/html")
            .header("X-Custom", "value");

        assert_eq!(req.headers.len(), 2);
        assert_eq!(
            req.headers[0],
            ("Accept".to_string(), "text/html".to_string())
        );
        assert_eq!(
            req.headers[1],
            ("X-Custom".to_string(), "value".to_string())
        );
    }

    #[test]
    fn request_builder_json_sets_content_type() {
        let http = Http::new();
        let req = http
            .post("https://example.com")
            .json(&serde_json::json!({"key": "value"}))
            .expect("serialize json");

        assert!(req.body.is_some());
        assert!(
            req.headers
                .iter()
                .any(|(k, v)| k == "Content-Type" && v == "application/json")
        );
    }

    #[test]
    fn request_builder_per_request_overrides() {
        let http = Http::new();
        let req = http
            .get("https://example.com")
            .timeout(Duration::from_secs(5))
            .max_size(2048);

        assert_eq!(req.timeout, Some(Duration::from_secs(5)));
        assert_eq!(req.max_size, Some(2048));
    }

    #[test]
    fn http_response_header_lookup_is_case_insensitive() {
        let resp = HttpResponse {
            status: 200,
            headers: vec![
                ("Content-Type".to_string(), "text/html".to_string()),
                ("X-Request-Id".to_string(), "abc123".to_string()),
            ],
            inner: None,
            buffer: Vec::new(),
            max_size: DEFAULT_MAX_SIZE,
        };

        assert_eq!(resp.header("content-type"), Some("text/html"));
        assert_eq!(resp.header("CONTENT-TYPE"), Some("text/html"));
        assert_eq!(resp.header("Content-Type"), Some("text/html"));
        assert_eq!(resp.header("x-request-id"), Some("abc123"));
        assert_eq!(resp.header("nonexistent"), None);
    }

    #[test]
    fn http_response_accumulated_empty_without_reads() {
        let resp = HttpResponse {
            status: 200,
            headers: Vec::new(),
            inner: None,
            buffer: Vec::new(),
            max_size: DEFAULT_MAX_SIZE,
        };

        assert!(resp.accumulated().is_empty());
    }

    #[test]
    fn http_response_read_chunk_returns_none_when_aborted() {
        let mut resp = HttpResponse {
            status: 200,
            headers: Vec::new(),
            inner: None,
            buffer: vec![1, 2, 3],
            max_size: DEFAULT_MAX_SIZE,
        };

        // No inner stream → read_chunk returns None.
        assert!(resp.read_chunk().expect("no error").is_none());
        // Buffer is still accessible.
        assert_eq!(resp.accumulated(), &[1, 2, 3]);
    }

    #[test]
    fn abort_preserves_buffer() {
        let mut resp = HttpResponse {
            status: 200,
            headers: Vec::new(),
            inner: None,
            buffer: vec![10, 20, 30],
            max_size: DEFAULT_MAX_SIZE,
        };

        resp.abort();
        assert_eq!(resp.accumulated(), &[10, 20, 30]);
        assert!(resp.read_chunk().expect("no error").is_none());
    }
}
