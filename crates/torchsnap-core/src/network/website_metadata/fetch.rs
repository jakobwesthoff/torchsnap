// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTTP fetching layer for website metadata extraction.
//!
//! Bridges the `network::Http` client with the pure extraction functions
//! in `metadata.rs`. Uses a two-phase streaming approach to minimize
//! bandwidth: phase 1 reads up to 256 KB (or until end-of-head markers),
//! phase 2 reads another 256 KB if metadata was incomplete.
//!
//! All functions are synchronous — `Http` handles the sync-to-async
//! bridging internally via the host's Tokio runtime handle.

use std::time::Duration;

use thiserror::Error;
use url::Url;

use super::metadata::{self, FaviconImageData, PageMetadata};
use crate::network::Http;

// =========================================================
// Constants
// =========================================================

/// Phase 1 streaming cap: we attempt early metadata extraction after
/// reading this many bytes (or seeing `</head>` / `<body`).
const EARLY_CHECK_SIZE: usize = 256 * 1024;

/// Maximum total download: phase 1 + phase 2 combined. After reaching
/// this limit we use whatever metadata we have — no further reading.
const MAX_DOWNLOAD_SIZE: usize = 512 * 1024;

/// Request timeout for page and favicon fetches. Covers the
/// whole request (connect + headers + body), so an unreachable
/// or slow host fails after this bound. Tight on purpose: the
/// open-url gadget runs this synchronously per-keystroke and
/// anything longer noticeably stalls the search UI.
const FETCH_TIMEOUT: Duration = Duration::from_secs(2);

/// Maximum size for a favicon image download.
const MAX_FAVICON_SIZE: u64 = 256 * 1024;

// =========================================================
// Error types
// =========================================================

/// Errors specific to metadata fetching.
///
/// These are module-internal typed errors for distinguishing failure
/// modes. The service layer maps them to `MetadataResult` variants.
#[derive(Error, Debug)]
pub enum FetchError {
    #[error("HTTP request failed")]
    Http(#[from] anyhow::Error),

    #[error("response is not HTML (content-type: {content_type})")]
    NotHtml { content_type: String },

    #[error("response is not a valid image (content-type: {content_type})")]
    NotImage { content_type: String },
}

// =========================================================
// Page metadata fetching
// =========================================================

/// Fetch the root page at `base_url` and extract metadata.
///
/// Uses a two-phase streaming approach:
/// 1. Read up to 256 KB or `</head>`/`<body` marker, try extraction.
///    If all fields present → return early without downloading more.
/// 2. Continue reading up to 512 KB total, re-extract with full content.
///
/// Returns the best metadata we could extract, even if partial. The
/// caller decides what to do with incomplete results. URL construction
/// is the caller's responsibility — production code builds
/// `https://{domain}/`; tests substitute a mock-server URL.
pub fn fetch_page_metadata(http: &Http, base_url: &Url) -> Result<PageMetadata, FetchError> {
    let url_string = base_url.as_str();

    let mut response = http
        .get(url_string)
        .timeout(FETCH_TIMEOUT)
        .max_size(MAX_DOWNLOAD_SIZE as u64)
        .send()
        .map_err(FetchError::Http)?;

    // Check Content-Type before reading the body. Servers that return
    // non-HTML responses (redirects to APIs, binary files, etc.) are
    // not useful for metadata extraction.
    let content_type = response.header("content-type").unwrap_or("").to_string();

    if !content_type.contains("text/html") {
        return Err(FetchError::NotHtml { content_type });
    }

    // =========================================================
    // Phase 1 — Stream initial portion and attempt early extraction
    // =========================================================
    //
    // Metadata tags (title, description, favicon) live in <head>,
    // which is typically well within the first few KB. We stream
    // chunks until we see an end-of-head marker or reach the early
    // check size, then try to extract.

    loop {
        match response.read_chunk() {
            Ok(Some(_chunk)) => {
                let accumulated = response.accumulated();

                // Check for end-of-head markers or size cap.
                let reached_limit = accumulated.len() >= EARLY_CHECK_SIZE;
                let found_marker = if !reached_limit {
                    let lower = String::from_utf8_lossy(accumulated).to_lowercase();
                    lower.contains("</head>") || lower.contains("<body")
                } else {
                    false
                };

                if reached_limit || found_marker {
                    let html = String::from_utf8_lossy(accumulated);
                    let early_metadata = metadata::extract_metadata(&html, base_url);

                    if early_metadata.is_complete() {
                        response.abort();
                        return Ok(early_metadata);
                    }
                    break;
                }
            }
            Ok(None) => {
                // Stream exhausted before reaching the early check size.
                // Extract from whatever we have.
                let html = String::from_utf8_lossy(response.accumulated());
                return Ok(metadata::extract_metadata(&html, base_url));
            }
            Err(e) => return Err(FetchError::Http(e)),
        }
    }

    // =========================================================
    // Phase 2 — Continue streaming up to MAX_DOWNLOAD_SIZE
    // =========================================================
    //
    // Metadata was incomplete from the initial portion. Read
    // the rest (up to the max limit) and try again with the
    // full document.

    let full_body = response.bytes().map_err(FetchError::Http)?;
    let html = String::from_utf8_lossy(&full_body);
    Ok(metadata::extract_metadata(&html, base_url))
}

// =========================================================
// Favicon image fetching
// =========================================================

/// Download a favicon image and validate it.
///
/// Handles both HTTP URLs and `data:` URIs. For HTTP URLs, validates
/// that the response is an actual image using a three-step strategy:
/// 1. Trust the server's `Content-Type: image/*` header.
/// 2. Fall back to magic-byte detection via the `infer` crate.
/// 3. Check for SVG (`<svg` tag in first 4 KB).
pub fn fetch_favicon_image(http: &Http, favicon_url: &str) -> Result<FaviconImageData, FetchError> {
    // Handle data: URIs — decode inline, no network request needed.
    if let Some((mime, bytes)) = metadata::decode_data_uri(favicon_url) {
        return Ok(FaviconImageData {
            url: favicon_url.to_string(),
            image_data: bytes,
            content_type: mime,
        });
    }

    let mut response = http
        .get(favicon_url)
        .timeout(FETCH_TIMEOUT)
        .max_size(MAX_FAVICON_SIZE)
        .send()
        .map_err(FetchError::Http)?;

    let server_content_type = response.header("content-type").unwrap_or("").to_string();

    let bytes = response.bytes().map_err(FetchError::Http)?;

    // Defence in depth: detect compressed payloads that slipped past
    // the HTTP layer. The reqwest client is configured to decode
    // `Content-Encoding: gzip|br|deflate|zstd` transparently, but a
    // misconfigured CDN can still hand us a compressed body without
    // advertising it (or with a stale cache header), in which case
    // the bytes would land on disk under an `image/*` extension and
    // render as a broken image. Reject loudly so the regression is
    // visible instead of being silently cached.
    if let Some(encoding) = looks_compressed(&bytes) {
        log::warn!(
            "favicon at {favicon_url} looks {encoding}-compressed \
             (server content-type: {server_content_type:?}); \
             rejecting to avoid caching unreadable bytes"
        );
        return Err(FetchError::NotImage {
            content_type: server_content_type,
        });
    }

    // Strategy 1: Trust the server if it explicitly declares an image type.
    if server_content_type.starts_with("image/") {
        return Ok(FaviconImageData {
            url: favicon_url.to_string(),
            image_data: bytes,
            content_type: server_content_type,
        });
    }

    // Strategy 2: Magic-byte detection for raster formats.
    if let Some(kind) = infer::get(&bytes)
        && kind.matcher_type() == infer::MatcherType::Image
    {
        return Ok(FaviconImageData {
            url: favicon_url.to_string(),
            image_data: bytes,
            content_type: kind.mime_type().to_string(),
        });
    }

    // Strategy 3: SVG is text-based and not detected by `infer`.
    // Check for an `<svg` tag in the first few KB as a fallback.
    if metadata::is_likely_svg(&bytes) {
        return Ok(FaviconImageData {
            url: favicon_url.to_string(),
            image_data: bytes,
            content_type: "image/svg+xml".to_string(),
        });
    }

    Err(FetchError::NotImage {
        content_type: server_content_type,
    })
}

/// Detect whether `bytes` start with a known compressed-stream magic
/// number. Returns the encoding name when matched.
///
/// Brotli is intentionally absent — it has no fixed magic prefix and
/// can't be reliably distinguished from arbitrary binary input. Relying
/// on the `brotli` reqwest feature for transparent decoding is the only
/// option there.
fn looks_compressed(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        Some("gzip")
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Some("zstd")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_compressed_detects_gzip_magic() {
        assert_eq!(looks_compressed(&[0x1f, 0x8b, 0x08, 0x00]), Some("gzip"));
    }

    #[test]
    fn looks_compressed_detects_zstd_magic() {
        assert_eq!(
            looks_compressed(&[0x28, 0xb5, 0x2f, 0xfd, 0x00]),
            Some("zstd")
        );
    }

    #[test]
    fn looks_compressed_passes_through_real_image_bytes() {
        // PNG signature
        assert_eq!(looks_compressed(&[0x89, b'P', b'N', b'G']), None);
        // SVG ASCII prefix
        assert_eq!(looks_compressed(b"<svg "), None);
        // Empty body
        assert_eq!(looks_compressed(&[]), None);
    }

    #[test]
    fn a_failed_request_keeps_its_chain_as_the_source_of_the_fetch_error() {
        let cause = anyhow::anyhow!("connection refused").context("send the request");
        let error = FetchError::Http(cause);

        assert_eq!(error.to_string(), "HTTP request failed");
        assert_eq!(
            crate::error::Chain(&error).to_string(),
            "HTTP request failed: send the request: connection refused"
        );
    }
}
