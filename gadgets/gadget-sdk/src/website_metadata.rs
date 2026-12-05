// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ergonomic wrappers around the host's `website-metadata` interface.
//!
//! The raw WIT exposes
//! `lookup(domain) -> Result<LookupResult, WebsiteMetadataError>`
//! where the error type carries two variants that are bugs of the gadget
//! rather than recoverable runtime conditions (`InvalidDomain` is bad
//! input, `Other` a failure the host does not classify; a missing manifest
//! grant never gets this far, since the host refuses such a gadget at
//! load). The double-layer match plus per-call-site error handling adds
//! noise without adding expressive power, so this module wraps the WIT
//! into:
//!
//! - A flat [`Metadata`] enum that mirrors the WIT's `LookupResult`
//!   variants 1:1 (`Found` / `NoData` / `Unreachable` / `Pending`)
//!   minus the outer `Result` layer.
//! - [`lookup_cached`] returning [`Metadata`], with the WIT's error
//!   variants logged via the host's `logging` interface and folded into
//!   `Unreachable` (errors are not "the host reached the domain," so
//!   `Unreachable` is the closer fold than `NoData`).
//! - [`favicon_or`], the one-line idiom for the most common case:
//!   "give me the cached favicon, or this fallback icon."
//!
//! The error string is discarded after logging. Gadgets that need
//! to surface it should call [`lookup`], which awaits a fetch and returns
//! the error.
//!
//! # Example
//!
//! ```ignore
//! use torchsnap_gadget_sdk::prelude::*;
//!
//! let icon = website_metadata::favicon_or(
//!     "example.com",
//!     Icon::HeroIcon("globe-alt".into()),
//! );
//! ```

use std::fmt;

use crate::Icon;
use crate::executor::{RequestError, awaited, settled};
use crate::imports::website_metadata as host;
use crate::torchsnap::host::website_metadata as wit;

/// The metadata the host holds for a site.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    pub title: Option<String>,
    pub description: Option<String>,
    /// The favicon as an asset reference to use as an `asset-icon`: a path
    /// the host serves or a `torchsnap-favicon://` URL. `None` when the
    /// site has none.
    pub favicon: Option<String>,
}

impl CacheEntry {
    /// An entry with the given texts, for a test that answers a lookup.
    pub fn new(title: Option<&str>, description: Option<&str>, favicon: Option<&str>) -> Self {
        Self {
            title: title.map(str::to_owned),
            description: description.map(str::to_owned),
            favicon: favicon.map(str::to_owned),
        }
    }
}

impl From<wit::CacheEntry> for CacheEntry {
    fn from(entry: wit::CacheEntry) -> Self {
        Self {
            title: entry.title,
            description: entry.description,
            favicon: entry.favicon,
        }
    }
}

impl From<CacheEntry> for wit::CacheEntry {
    fn from(entry: CacheEntry) -> Self {
        Self {
            title: entry.title,
            description: entry.description,
            favicon: entry.favicon,
            props: Vec::new(),
        }
    }
}

/// Why a lookup or a fetch gave no answer.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebsiteMetadataError {
    /// The domain is empty, oversized or not a bare host name.
    InvalidDomain(String),
    /// A failure no case above names.
    Other(String),
}

impl From<wit::WebsiteMetadataError> for WebsiteMetadataError {
    fn from(error: wit::WebsiteMetadataError) -> Self {
        match error {
            wit::WebsiteMetadataError::InvalidDomain(why) => Self::InvalidDomain(why),
            wit::WebsiteMetadataError::Other(why) => Self::Other(why),
        }
    }
}

impl From<WebsiteMetadataError> for wit::WebsiteMetadataError {
    fn from(error: WebsiteMetadataError) -> Self {
        match error {
            WebsiteMetadataError::InvalidDomain(why) => Self::InvalidDomain(why),
            WebsiteMetadataError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for WebsiteMetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDomain(why) => write!(f, "invalid domain: {why}"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for WebsiteMetadataError {}

// =========================================================
// Metadata — flattened lookup result
// =========================================================

/// Outcome of a metadata lookup.
///
/// Mirrors the WIT's `LookupResult` variants 1:1 minus the
/// outer `Result` / `WebsiteMetadataError` layer, which the
/// wrapper logs and folds into `Unreachable`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Metadata {
    /// Host returned cached metadata for the domain.
    Found(CacheEntry),
    /// Host reached the domain but extracted no usable metadata
    /// (no `<title>`, no parseable Open Graph, etc.). Mirrors
    /// the WIT `reachable-no-data` variant.
    NoData,
    /// Host could not reach the domain (DNS failure, connection
    /// refused, network down, ...). Mirrors the WIT `unreachable`
    /// variant. The wrapper also folds `InvalidDomain` and `Other`
    /// errors here after logging, since they are bugs that won't
    /// resolve by retrying.
    Unreachable,
    /// Cold cache, no fetch started. Only ever returned from
    /// [`lookup_cached`]; [`lookup`] fetches and never returns
    /// this.
    Pending,
}

impl From<wit::LookupResult> for Metadata {
    fn from(result: wit::LookupResult) -> Self {
        match result {
            wit::LookupResult::Hit(entry) => Self::Found(entry.into()),
            wit::LookupResult::ReachableNoData => Self::NoData,
            wit::LookupResult::Unreachable => Self::Unreachable,
            wit::LookupResult::Pending => Self::Pending,
        }
    }
}

impl From<Metadata> for wit::LookupResult {
    fn from(metadata: Metadata) -> Self {
        match metadata {
            Metadata::Found(entry) => Self::Hit(entry.into()),
            Metadata::NoData => Self::ReachableNoData,
            Metadata::Unreachable => Self::Unreachable,
            Metadata::Pending => Self::Pending,
        }
    }
}

// =========================================================
// Lookup helpers
// =========================================================

/// Cache-only lookup that never blocks the calling thread.
///
/// On a cold cache the host answers [`Metadata::Pending`] and starts no
/// fetch; [`lookup`] fetches. Use this on hot paths like
/// per-keystroke `search()`, where a network round-trip is unacceptable.
pub fn lookup_cached(domain: &str) -> Metadata {
    dispatch(domain)
}

/// Look `domain` up on the host and wait for the answer inside a task.
///
/// The host answers from its cache when it can and fetches the page
/// otherwise, so unlike [`lookup_cached`] this never answers
/// [`Metadata::Pending`]. A malformed domain is an error the caller
/// sees, not a folded `Unreachable`.
pub async fn lookup(domain: &str) -> Result<Metadata, RequestError<WebsiteMetadataError>> {
    let started = host::start_fetch(domain);
    settled(awaited::<Result<Metadata, WebsiteMetadataError>>(started).await)
}

/// Cache-first favicon lookup with caller-supplied fallback.
///
/// Reads the cache only, so it never blocks. Returns
/// the cached favicon on a hit, or `fallback` for any other
/// outcome (cold cache, no data, unreachable, error). The
/// canonical idiom for gadgets that just want a favicon-or-
/// default for a domain in their result list.
pub fn favicon_or(domain: &str, fallback: Icon) -> Icon {
    match lookup_cached(domain) {
        Metadata::Found(entry) => icon_of(entry.favicon, fallback),
        Metadata::NoData | Metadata::Unreachable | Metadata::Pending => fallback,
    }
}

/// The favicon reference of a cache entry as an icon, or `fallback` for a
/// site without one.
fn icon_of(favicon: Option<String>, fallback: Icon) -> Icon {
    favicon.map_or(fallback, Icon::AssetIcon)
}

// =========================================================
// Internal dispatch
//
// Both error variants are bugs that cannot recover at runtime:
// `InvalidDomain` means the gadget passed a malformed domain string,
// `Other` a failure the host does not classify. We log loudly via the
// host so the bug surfaces in the host's log view, then fold
// to `Unreachable` so call sites don't have to plumb error
// handling through every result construction. `Unreachable`
// (rather than `NoData`) is the closer fold: errors are not
// "the host reached the domain successfully and found
// nothing," they are "the lookup never produced an answer."
// =========================================================
fn dispatch(domain: &str) -> Metadata {
    match host::lookup(domain) {
        Ok(result) => result.into(),
        Err(wit::WebsiteMetadataError::Other(reason)) => {
            crate::error!(
                domain = domain, reason = reason;
                "website-metadata lookup failed"
            );
            Metadata::Unreachable
        }
        Err(wit::WebsiteMetadataError::InvalidDomain(reason)) => {
            crate::warn!(
                domain = domain, reason = reason;
                "website-metadata rejected domain as invalid"
            );
            Metadata::Unreachable
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favicon_or_returns_an_icon_of_the_model_crate() {
        let fakes = crate::testing::fakes();
        fakes.set_website(
            "example.com",
            Metadata::Found(CacheEntry::new(
                None,
                None,
                Some("torchsnap-favicon://localhost/e.png"),
            )),
        );
        let fallback = Icon::HeroIcon("globe-alt".into());

        assert_eq!(
            favicon_or("example.com", fallback.clone()),
            Icon::AssetIcon("torchsnap-favicon://localhost/e.png".into())
        );
        assert_eq!(favicon_or("unknown.example", fallback.clone()), fallback);
    }

    #[test]
    fn a_favicon_reference_becomes_an_asset_icon() {
        let icon = icon_of(
            Some("torchsnap-favicon://localhost/a.png".into()),
            Icon::Emoji("x".into()),
        );
        assert!(
            matches!(icon, Icon::AssetIcon(ref r) if r == "torchsnap-favicon://localhost/a.png")
        );
    }

    #[test]
    fn a_site_without_a_favicon_gets_the_fallback() {
        let icon = icon_of(None, Icon::Emoji("x".into()));
        assert!(matches!(icon, Icon::Emoji(ref e) if e == "x"));
    }

    #[test]
    fn an_entry_for_a_test_is_built_from_its_three_texts() {
        let entry = CacheEntry::new(Some("T"), None, Some("torchsnap-favicon://x"));
        assert_eq!(entry.title.as_deref(), Some("T"));
        assert_eq!(entry.description, None);
        assert_eq!(entry.favicon.as_deref(), Some("torchsnap-favicon://x"));
        assert!(wit::CacheEntry::from(entry).props.is_empty());
    }

    #[test]
    fn a_lookup_result_converts_both_ways_and_the_host_one_carries_no_props() {
        for metadata in [
            Metadata::Found(CacheEntry::new(Some("T"), None, None)),
            Metadata::NoData,
            Metadata::Unreachable,
            Metadata::Pending,
        ] {
            let host = wit::LookupResult::from(metadata.clone());
            if let wit::LookupResult::Hit(entry) = &host {
                assert!(entry.props.is_empty());
            }
            assert_eq!(Metadata::from(host), metadata);
        }
    }

    #[test]
    fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
        let cases = [
            (
                wit::WebsiteMetadataError::InvalidDomain("a".into()),
                WebsiteMetadataError::InvalidDomain("a".into()),
            ),
            (
                wit::WebsiteMetadataError::Other("b".into()),
                WebsiteMetadataError::Other("b".into()),
            ),
        ];
        for (host, ours) in cases {
            assert_eq!(WebsiteMetadataError::from(host), ours.clone());
            assert_eq!(
                WebsiteMetadataError::from(wit::WebsiteMetadataError::from(ours.clone())),
                ours
            );
        }
    }
}
