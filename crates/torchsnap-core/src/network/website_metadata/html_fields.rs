// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared HTML field extraction helpers.
//!
//! Centralizes the CSS selector logic for extracting common metadata fields
//! (title, description) from parsed HTML documents. The website metadata
//! service delegates to these functions for page metadata extraction.
//!
//! Adapted from the squirly project's `html_fields.rs`.

use scraper::{Html, Selector};

// =========================================================
// Public extraction functions
// =========================================================

/// Extracts the page title from an HTML document.
///
/// Fallback chain: `og:title` meta tag > `<title>` element.
pub fn extract_title(document: &Html) -> Option<String> {
    meta_content(document, r#"meta[property="og:title"]"#).or_else(|| title_tag(document))
}

/// Extracts the page description from an HTML document.
///
/// Fallback chain: `og:description` meta tag > `<meta name="description">`.
pub fn extract_description(document: &Html) -> Option<String> {
    meta_content(document, r#"meta[property="og:description"]"#)
        .or_else(|| meta_content(document, r#"meta[name="description"]"#))
}

// =========================================================
// Internal helpers
// =========================================================

/// Extracts the `content` attribute from the first element matching the given
/// CSS selector. Returns `None` if nothing matches or the content is empty.
fn meta_content(document: &Html, selector: &str) -> Option<String> {
    let sel = Selector::parse(selector).expect("hardcoded selector is valid");
    document
        .select(&sel)
        .next()
        .and_then(|el| el.value().attr("content"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Extracts the text content of the `<title>` element.
fn title_tag(document: &Html) -> Option<String> {
    let sel = Selector::parse("title").expect("hardcoded selector is valid");
    document
        .select(&sel)
        .next()
        .map(|el| el.text().collect::<String>())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "html_fields_tests.rs"]
mod tests;
