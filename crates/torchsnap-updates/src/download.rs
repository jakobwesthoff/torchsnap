// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTTP downloads with a size cap.
//!
//! The engine fetches the feed and the archive through [`Downloader`],
//! so its tests run on a fake without a network. [`HttpDownloader`] is
//! the real one: core's `reqwest` (rustls, the macOS certificate store)
//! driven to completion on core's runtime, redirects followed (GitHub
//! release downloads redirect to a CDN).
//!
//! A body is read into memory, as the Tauri updater does, and the read
//! stops at a caller-given limit: an announced `Content-Length` above it
//! fails before anything is read, a longer stream fails once it passes
//! it. A body that arrives slower than a minimum throughput fails too.

use std::time::{Duration, Instant};

use reqwest::header::ACCEPT;
use reqwest::redirect;
use url::Url;

use torchsnap_base::error::Cause;
use torchsnap_base::runtime;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest wait for the next bytes of a response, so a stalled
/// download fails while a slow one keeps going.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_REDIRECTS: usize = 10;
/// A server that sends a byte now and then never trips [`READ_TIMEOUT`],
/// so past this grace period a download must average at least
/// [`MIN_THROUGHPUT`] bytes per second. At that floor the 0.16.0 archive
/// takes about four hours.
const THROUGHPUT_GRACE: Duration = Duration::from_secs(120);
const MIN_THROUGHPUT: u64 = 4 * 1024;

/// A successful (2xx) response. 204 arrives here with an empty body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    /// No response: DNS, connection, TLS, a refused plain-http URL, a
    /// body cut short. The source is `reqwest`'s error or a message.
    #[error("the transfer failed")]
    Transport(#[source] Cause),
    /// A response with a status outside 2xx.
    #[error("the server answered with status {0}")]
    Status(u16),
    #[error("the response is larger than {limit} bytes")]
    TooLarge { limit: u64 },
}

pub trait Downloader: Send + Sync {
    /// GETs `url` with `Accept: <accept>` and returns at most `limit`
    /// body bytes. `progress` receives the bytes read so far and the
    /// announced length. Blocks; must not be called from an async task.
    fn get(
        &self,
        url: &Url,
        accept: &str,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Response, DownloadError>;
}

/// The URLs the updater fetches from: https anywhere, and plain http only
/// on 127.0.0.1 when `allow_local_http` is set for the local rehearsal.
pub fn url_allowed(url: &Url, allow_local_http: bool) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => allow_local_http && url.host_str() == Some("127.0.0.1"),
        _ => false,
    }
}

pub struct HttpDownloader {
    client: reqwest::Client,
    allow_local_http: bool,
}

impl HttpDownloader {
    /// Every request and every redirect target must pass [`url_allowed`].
    pub fn new(allow_local_http: bool) -> Self {
        let policy = redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if !url_allowed(attempt.url(), allow_local_http) {
                let refused = format!("refused a redirect to {}", attempt.url());
                attempt.error(refused)
            } else {
                attempt.follow()
            }
        });
        // Without transparent decompression the body is the exact bytes
        // the server sent, which is what the signature covers.
        let client = reqwest::Client::builder()
            .https_only(!allow_local_http)
            .redirect(policy)
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .user_agent("Torchsnap updater")
            .build()
            .expect("a client with these settings always builds");
        Self {
            client,
            allow_local_http,
        }
    }
}

impl Downloader for HttpDownloader {
    fn get(
        &self,
        url: &Url,
        accept: &str,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Response, DownloadError> {
        let transport = |error: reqwest::Error| DownloadError::Transport(Box::new(error));
        if !url_allowed(url, self.allow_local_http) {
            return Err(DownloadError::Transport(
                format!("refused to fetch {url}").into(),
            ));
        }
        runtime::block_on(async {
            let mut response = self
                .client
                .get(url.as_str())
                .header(ACCEPT, accept)
                .send()
                .await
                .map_err(transport)?;
            let status = response.status().as_u16();
            if !(200..300).contains(&status) {
                return Err(DownloadError::Status(status));
            }
            let started = Instant::now();
            let mut body = CappedBody::new(response.content_length(), limit)?;
            while let Some(chunk) = response.chunk().await.map_err(transport)? {
                body.push(&chunk, started.elapsed(), progress)?;
            }
            Ok(Response {
                status,
                body: body.finish()?,
            })
        })
    }
}

/// Collects a body chunk by chunk and stops at the limit.
struct CappedBody {
    body: Vec<u8>,
    content_length: Option<u64>,
    limit: u64,
}

impl CappedBody {
    fn new(content_length: Option<u64>, limit: u64) -> Result<Self, DownloadError> {
        if content_length.is_some_and(|length| length > limit) {
            return Err(DownloadError::TooLarge { limit });
        }
        Ok(Self {
            body: Vec::new(),
            content_length,
            limit,
        })
    }

    fn push(
        &mut self,
        chunk: &[u8],
        elapsed: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), DownloadError> {
        if self.body.len() as u64 + chunk.len() as u64 > self.limit {
            return Err(DownloadError::TooLarge { limit: self.limit });
        }
        self.body.extend_from_slice(chunk);
        if elapsed > THROUGHPUT_GRACE
            && (self.body.len() as u64) < MIN_THROUGHPUT.saturating_mul(elapsed.as_secs())
        {
            return Err(DownloadError::Transport(
                format!("the download is slower than {MIN_THROUGHPUT} bytes per second").into(),
            ));
        }
        progress(self.body.len() as u64, self.content_length);
        Ok(())
    }

    fn finish(self) -> Result<Vec<u8>, DownloadError> {
        if let Some(length) = self.content_length
            && length != self.body.len() as u64
        {
            return Err(DownloadError::Transport(
                format!("the body ended after {} of {length} bytes", self.body.len()).into(),
            ));
        }
        Ok(self.body)
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
