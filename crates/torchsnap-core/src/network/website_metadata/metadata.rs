// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Page metadata and favicon extraction from HTML.
//!
//! Pure functions for parsing HTML documents and extracting metadata fields
//! (title, description, favicon URL). No I/O — all functions operate on
//! in-memory strings and return data structures.
//!
//! Fetch orchestration lives in the sibling `fetch` module;
//! this module holds only extraction logic.

use scraper::{Html, Selector};
use url::Url;

use super::html_fields;

// =========================================================
// Public types
// =========================================================

/// Extracted page metadata from an HTML document.
#[derive(Clone, Debug, Default)]
pub struct PageMetadata {
    /// Page title (from og:title or `<title>`)
    pub title: Option<String>,
    /// Page description (from og:description or `<meta name="description">`)
    pub description: Option<String>,
    /// URL of the page's favicon image
    pub favicon_url: Option<String>,
}

impl PageMetadata {
    /// Returns `true` when all three metadata fields are populated,
    /// allowing callers to short-circuit further fetching.
    pub fn is_complete(&self) -> bool {
        self.title.is_some() && self.description.is_some() && self.favicon_url.is_some()
    }
}

/// Downloaded favicon image data, ready for storage.
pub struct FaviconImageData {
    /// The URL the image was fetched from.
    // Sibling of `image_data` and `content_type` below, which
    // `fetch_and_store_favicon` reads; no in-repo caller reads `url` back
    // off this struct.
    #[allow(dead_code)]
    pub url: String,
    /// Raw image bytes.
    pub image_data: Vec<u8>,
    /// MIME type of the image (e.g. "image/png", "image/x-icon").
    pub content_type: String,
}

// =========================================================
// HTML metadata extraction
// =========================================================

/// Extracts metadata from an HTML document string.
///
/// Priority for each field:
/// - **Title**: `og:title` meta tag > `<title>` element
/// - **Description**: `og:description` meta tag > `<meta name="description">`
/// - **Favicon**: All `<link>` elements with favicon-related `rel` attributes
///   are collected and scored. Format quality dominates (SVG > PNG > other >
///   ICO), with declared pixel area as tiebreaker. Falls back to
///   `{origin}/favicon.ico` when no favicon links are present.
pub fn extract_metadata(html: &str, base_url: &Url) -> PageMetadata {
    let document = Html::parse_document(html);

    let title = html_fields::extract_title(&document);
    let description = html_fields::extract_description(&document);
    let favicon_url = extract_favicon(&document, base_url);

    PageMetadata {
        title,
        description,
        favicon_url,
    }
}

// =========================================================
// Inline data: URI decoding
// =========================================================

/// Decodes a `data:` URI into its MIME type and raw bytes.
///
/// Accepts both base64-encoded payloads (`data:image/png;base64,...`) and
/// percent-encoded payloads (`data:image/svg+xml,%3Csvg...`). Unencoded plain
/// text payloads (some inline SVGs) also pass through correctly because
/// percent-decoding is a no-op on characters that are not percent-escaped.
///
/// Only `image/*` MIME types are accepted — non-image data URIs cannot be
/// favicon images. Returns `None` for malformed or non-image URIs.
///
/// The returned MIME type is lower-cased and stripped of any parameters
/// (e.g. `"image/svg+xml;charset=utf-8"` → `"image/svg+xml"`).
pub fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    // Strip the mandatory "data:" scheme prefix.
    let rest = uri.strip_prefix("data:")?;

    // The first comma separates the header (MIME type + flags) from the payload.
    let (header, encoded_data) = rest.split_once(',')?;

    // Detect base64 encoding and isolate the MIME type portion.
    let (mime_part, is_base64) = if let Some(m) = header.strip_suffix(";base64") {
        (m, true)
    } else {
        (header, false)
    };

    // The MIME type is the first semicolon-delimited segment of the header.
    // Normalize to lowercase per RFC 2397.
    let mime_type = mime_part
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    // Reject non-image types — they cannot be valid favicon images.
    if !mime_type.starts_with("image/") {
        return None;
    }

    let bytes: Vec<u8> = if is_base64 {
        use base64::Engine;
        // Some generators insert whitespace or line breaks into the base64
        // payload. Remove it before decoding.
        base64::engine::general_purpose::STANDARD
            .decode(encoded_data.trim())
            .ok()?
    } else {
        // Percent-decode the payload. This is a no-op for characters that are
        // not percent-escaped, so plain-text SVG URIs work correctly too.
        percent_encoding::percent_decode_str(encoded_data).collect()
    };

    Some((mime_type, bytes))
}

// =========================================================
// Image validation helpers
// =========================================================

/// Checks if the given bytes look like an SVG image.
///
/// SVG is XML-based and not detected by magic-byte libraries like `infer`.
/// We look for an `<svg` tag in the first 4 KB, which covers both standalone
/// SVGs and those with an XML prolog.
pub fn is_likely_svg(bytes: &[u8]) -> bool {
    let check_len = bytes.len().min(4096);
    let prefix = String::from_utf8_lossy(&bytes[..check_len]).to_lowercase();
    prefix.contains("<svg")
}

// =========================================================
// Favicon scoring types and helpers
// =========================================================

/// Image format of a favicon candidate, used for scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FaviconFormat {
    Svg,
    Png,
    Ico,
    Other,
}

/// Parsed size information from a favicon's `sizes` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FaviconSize {
    Pixels { width: u32, height: u32 },
    Any,
}

/// The `rel` attribute variant that identified this link as a favicon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FaviconRel {
    Icon,
    AppleTouchIcon,
}

/// A single favicon candidate extracted from a `<link>` element.
#[derive(Debug, Clone)]
struct FaviconCandidate {
    url: String,
    rel: FaviconRel,
    format: FaviconFormat,
    best_size: Option<FaviconSize>,
}

/// Parses the `rel` attribute value into a `FaviconRel`, if it
/// identifies the link as a favicon.
///
/// Handles the multi-token `rel` format (e.g. `"shortcut icon"`) and is
/// case-insensitive per the HTML spec.
fn parse_favicon_rel(rel: &str) -> Option<FaviconRel> {
    let lower = rel.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();

    if tokens.contains(&"apple-touch-icon") {
        Some(FaviconRel::AppleTouchIcon)
    } else if tokens.contains(&"icon") {
        Some(FaviconRel::Icon)
    } else {
        None
    }
}

/// Determines the image format from the `type` attribute or, as a fallback,
/// the file extension in the URL.
fn detect_favicon_format(type_attr: Option<&str>, href: &str) -> FaviconFormat {
    // Check explicit type attribute first — it's authoritative when present.
    if let Some(mime) = type_attr {
        let mime_lower = mime.to_ascii_lowercase();
        return match mime_lower.as_str() {
            "image/svg+xml" => FaviconFormat::Svg,
            "image/png" => FaviconFormat::Png,
            "image/x-icon" | "image/vnd.microsoft.icon" => FaviconFormat::Ico,
            _ if mime_lower.starts_with("image/") => FaviconFormat::Other,
            // Non-image type attribute — fall through to extension detection.
            _ => format_from_extension(href),
        };
    }

    format_from_extension(href)
}

/// Infers the favicon format from the URL's file extension.
fn format_from_extension(href: &str) -> FaviconFormat {
    // Strip query string and fragment before checking the extension.
    let path = href.split('?').next().unwrap_or(href);
    let path = path.split('#').next().unwrap_or(path);

    if let Some(dot_pos) = path.rfind('.') {
        match path[dot_pos..].to_ascii_lowercase().as_str() {
            ".svg" => FaviconFormat::Svg,
            ".png" => FaviconFormat::Png,
            ".ico" => FaviconFormat::Ico,
            _ => FaviconFormat::Other,
        }
    } else {
        FaviconFormat::Other
    }
}

/// Parses the `sizes` attribute into the single largest `FaviconSize`.
///
/// The `sizes` attribute can contain multiple space-separated tokens
/// (e.g. `"16x16 32x32 192x192"`) or the keyword `"any"`.
fn parse_favicon_sizes(sizes: Option<&str>) -> Option<FaviconSize> {
    let sizes = sizes?.trim();
    if sizes.is_empty() {
        return None;
    }

    let mut best: Option<FaviconSize> = None;

    for token in sizes.split_whitespace() {
        let lower = token.to_ascii_lowercase();

        if lower == "any" {
            // "any" means the icon is scalable — always the best size.
            return Some(FaviconSize::Any);
        }

        // Parse "WxH" or "WXH" (case-insensitive separator).
        if let Some((w_str, h_str)) = lower.split_once('x')
            && let (Ok(w), Ok(h)) = (w_str.parse::<u32>(), h_str.parse::<u32>())
        {
            let candidate = FaviconSize::Pixels {
                width: w,
                height: h,
            };
            best = Some(match best {
                Some(FaviconSize::Pixels {
                    width: bw,
                    height: bh,
                }) if (bw as u64) * (bh as u64) >= (w as u64) * (h as u64) => FaviconSize::Pixels {
                    width: bw,
                    height: bh,
                },
                _ => candidate,
            });
        }
        // Ignore unparseable tokens silently.
    }

    best
}

/// Collects all favicon `<link>` candidates from the document.
fn collect_favicon_candidates(document: &Html, base_url: &Url) -> Vec<FaviconCandidate> {
    let selector = Selector::parse("link[href]").expect("static selector is valid");

    document
        .select(&selector)
        .filter_map(|el| {
            let attrs = el.value();
            let rel = parse_favicon_rel(attrs.attr("rel")?)?;
            let href = attrs.attr("href").filter(|h| !h.trim().is_empty())?;
            let resolved = base_url.join(href).ok()?;

            let format = detect_favicon_format(attrs.attr("type"), resolved.as_str());
            let best_size = parse_favicon_sizes(attrs.attr("sizes"));

            Some(FaviconCandidate {
                url: resolved.to_string(),
                rel,
                format,
                best_size,
            })
        })
        .collect()
}

/// Produces a `(format_score, size_score)` tuple for lexicographic comparison.
///
/// Format score dominates: SVG always wins regardless of size. Among rasters,
/// larger images are preferred. ICO is penalized because it's typically low-res
/// and uses a legacy container format.
fn score_favicon(candidate: &FaviconCandidate) -> (u32, u64) {
    let format_score = match candidate.format {
        FaviconFormat::Svg => 400,
        FaviconFormat::Png => 300,
        FaviconFormat::Other => 200,
        FaviconFormat::Ico => 100,
    };

    let size_score = match candidate.best_size {
        Some(FaviconSize::Any) => u64::MAX,
        Some(FaviconSize::Pixels { width, height }) => (width as u64) * (height as u64),
        // apple-touch-icon conventionally implies 180×180 when sizes is absent.
        None if candidate.rel == FaviconRel::AppleTouchIcon => 180 * 180,
        None => 0,
    };

    (format_score, size_score)
}

/// Selects the best favicon URL from a list of candidates.
fn select_best_favicon(candidates: Vec<FaviconCandidate>) -> Option<String> {
    candidates
        .into_iter()
        .max_by_key(score_favicon)
        .map(|c| c.url)
}

/// Extracts the best favicon URL from link elements using a scored selection
/// approach, resolving relative URLs against the page's base URL.
///
/// Collects all `<link>` elements with favicon-related `rel` attributes, scores
/// them by format quality and declared size, and returns the best match. Falls
/// back to `{origin}/favicon.ico` when no favicon links are present.
fn extract_favicon(document: &Html, base_url: &Url) -> Option<String> {
    let candidates = collect_favicon_candidates(document, base_url);
    select_best_favicon(candidates)
        .or_else(|| base_url.join("/favicon.ico").ok().map(|u| u.to_string()))
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
