// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// HTTP Client
//
// Driver-hiding wrapper around reqwest. The public API is
// entirely synchronous — internally it uses an async
// reqwest::Client and bridges to sync via
// `torchsnap_base::runtime::handle().block_on()`.
//
// reqwest::blocking::Client is deliberately avoided because
// it panics when used inside a tokio runtime, which is where
// the WASM host functions run.
//
// The response type wraps a live reqwest stream. Body data is
// read lazily via `read_chunk()`, allowing callers to process
// data incrementally and abort early when they have enough.
// `bytes()` consumes the full stream for the common one-shot
// case.
//
// The host uses the client for the `http` capability of a
// gadget and for the website metadata service.
// =========================================================

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use super::destination::refuse_private_host;
use torchsnap_base::error::Cause;

// =========================================================
// Default Configuration
// =========================================================

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// No size limit by default. Callers opt into limits per client
/// or per request via `HttpBuilder::max_size` or
/// `RequestBuilder::max_size`.
const DEFAULT_MAX_BODY_BYTES: u64 = u64::MAX;

/// Realistic Chrome-on-macOS user agent string. `Torchsnap/0.1`
/// is appended in the product token extension position, where
/// real browsers list extra engines and extensions. This avoids
/// triggering bot detection on sites that inspect the UA string.
const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36 Torchsnap/0.1";

// =========================================================
// Http — the client handle
// =========================================================

/// HTTP client with configurable defaults.
///
/// Wraps a `reqwest::Client`, which is internally `Arc`-based.
pub struct Http {
    client: reqwest::Client,
    public_addresses_only: bool,
    default_timeout: Duration,
    default_max_size: u64,
}

impl Http {
    /// Start building a client with custom defaults.
    pub fn builder() -> HttpBuilder {
        HttpBuilder {
            timeout: DEFAULT_TIMEOUT,
            max_size: DEFAULT_MAX_BODY_BYTES,
            accept_invalid_certs: false,
            public_addresses_only: false,
            redirect_check: None,
            resolver: None,
        }
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.request(reqwest::Method::GET, url)
    }

    /// Build a request with an arbitrary HTTP method.
    pub fn request(&self, method: reqwest::Method, url: &str) -> RequestBuilder {
        RequestBuilder {
            client: self.client.clone(),
            public_addresses_only: self.public_addresses_only,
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
pub type HopCheck = Arc<dyn Fn(&url::Url, Option<&url::Url>) -> Result<(), Cause> + Send + Sync>;

/// Builder for configuring an `Http` client before use.
pub struct HttpBuilder {
    timeout: Duration,
    max_size: u64,
    accept_invalid_certs: bool,
    public_addresses_only: bool,
    redirect_check: Option<HopCheck>,
    resolver: Option<super::GuardedResolver>,
}

impl HttpBuilder {
    /// Set the default request timeout. Individual requests can
    /// override this via `RequestBuilder::timeout`.
    #[must_use]
    pub fn default_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Set the default maximum response body size in bytes.
    /// Individual requests can override via
    /// `RequestBuilder::max_size`.
    #[must_use]
    pub fn max_size(mut self, bytes: u64) -> Self {
        self.max_size = bytes;
        self
    }

    /// Disable TLS certificate verification on the underlying
    /// reqwest client. Used to construct a parallel "insecure"
    /// client for gadgets that need to talk to local daemons
    /// shipped with self-signed certificates (e.g. Docker over
    /// TLS, k3s API server).
    #[must_use]
    pub fn accept_invalid_certs(mut self, accept: bool) -> Self {
        self.accept_invalid_certs = accept;
        self
    }

    /// Check every redirect with `check` before it is followed. reqwest's
    /// own limit of 10 redirects still applies to the ones it lets pass.
    #[must_use]
    pub fn redirect_check(mut self, check: HopCheck) -> Self {
        self.redirect_check = Some(check);
        self
    }

    /// Resolve names through `resolver`, which hands out only the
    /// addresses a request may connect to. Turns proxies off: through a
    /// proxy the proxy resolves the target, and the check could not hold
    /// for the address the request reaches.
    #[must_use]
    pub fn guarded_resolver(mut self, resolver: super::GuardedResolver) -> Self {
        self.resolver = Some(resolver);
        self
    }

    /// Keep every request off private addresses: the URL it names, each
    /// redirect, and the names, which `resolver` looks up. Takes the place
    /// of a redirect check and a resolver set before.
    #[must_use]
    pub fn public_addresses_only(mut self, resolver: super::GuardedResolver) -> Self {
        self.public_addresses_only = true;
        self.redirect_check(Arc::new(|next, _| refuse_private_host(next)))
            .guarded_resolver(resolver)
    }

    /// Build the `Http` client. Fails if the underlying reqwest
    /// client cannot be constructed (e.g. invalid TLS config).
    pub fn build(self) -> Result<Http> {
        let mut builder = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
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
            public_addresses_only: self.public_addresses_only,
            default_timeout: self.timeout,
            default_max_size: self.max_size,
        })
    }
}

// =========================================================
// RequestBuilder — configure a single request
// =========================================================

/// Builder for a single HTTP request. Obtained from `Http::get`
/// or `Http::request`. The builder accumulates configuration and
/// executes the request on `send()`.
pub struct RequestBuilder {
    client: reqwest::Client,
    public_addresses_only: bool,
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
    #[must_use]
    pub fn header(mut self, key: &str, value: &str) -> Self {
        self.headers.push((key.to_string(), value.to_string()));
        self
    }

    /// Set a raw byte body for the request.
    #[must_use]
    pub fn body(mut self, bytes: Vec<u8>) -> Self {
        self.body = Some(bytes);
        self
    }

    /// Override the timeout for this specific request.
    #[must_use]
    pub fn timeout(mut self, duration: Duration) -> Self {
        self.timeout = Some(duration);
        self
    }

    /// Override the maximum response body size for this request.
    #[must_use]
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
        torchsnap_base::runtime::handle().block_on(self.send_async())
    }

    /// Execute the request and return a streaming response.
    ///
    /// This initiates the HTTP request, reads the status and
    /// headers, and checks Content-Length against the max size
    /// limit (rejecting early if the server advertises a body
    /// larger than allowed). The response body is not read yet —
    /// use `read_chunk()` or `bytes()` on the returned
    /// `HttpResponse` to consume it.
    ///
    /// Dropping the future cancels the request and closes the
    /// connection.
    pub async fn send_async(self) -> Result<HttpResponse> {
        let timeout = self.timeout.unwrap_or(self.default_timeout);
        let max_size = self.max_size.unwrap_or(self.default_max_size);

        // The connector takes an IP literal without asking the resolver, and
        // the redirect check sees only the URLs after the first.
        if self.public_addresses_only {
            let url = url::Url::parse(&self.url).context("read the URL of the request")?;
            refuse_private_host(&url).map_err(anyhow::Error::msg)?;
        }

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
/// or all at once via `bytes()`. `abort()` stops early without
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
        torchsnap_base::runtime::handle().block_on(self.read_chunk_async())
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
        torchsnap_base::runtime::handle().block_on(self.bytes_async())
    }

    /// The awaiting form of `bytes`.
    pub async fn bytes_async(&mut self) -> Result<Vec<u8>> {
        // No context here: `read_chunk_async` names the failed step, and a
        // gadget sees only the outer message, so a second layer would hide
        // the size-limit sentence from it.
        while self.read_chunk_async().await?.is_some() {}
        Ok(std::mem::take(&mut self.buffer))
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
