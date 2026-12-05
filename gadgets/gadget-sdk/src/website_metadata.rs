// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ergonomic wrappers around the host's `website-metadata` interface.
//!
//! The raw WIT exposes
//! `lookup(domain) -> Result<LookupResult, WebsiteMetadataError>`
//! where the error type carries two variants that are programmer
//! bugs rather than recoverable runtime conditions
//! (`PermissionDenied` is a missing manifest grant, `InvalidDomain`
//! is bad input). The double-layer match plus per-call-site error
//! handling adds noise without adding expressive power, so this
//! module wraps the WIT into:
//!
//! - A flat [`Metadata`] enum that mirrors the WIT's `LookupResult`
//!   variants 1:1 (`Found` / `NoData` / `Unreachable` / `Pending`)
//!   minus the outer `Result` layer.
//! - [`lookup_cached`] returning [`Metadata`],
//!   with the WIT's two error variants logged via the host's
//!   `logging` interface and folded into `Unreachable` (errors
//!   are not "the host reached the domain," so `Unreachable` is
//!   the closer fold than `NoData`).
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

use crate::Icon;
use crate::executor::{RequestError, awaited, settled};
use crate::imports::website_metadata as host;

pub use crate::torchsnap::host::website_metadata::{
    CacheEntry, LookupResult, WebsiteMetadataError,
};

// =========================================================
// Metadata — flattened lookup result
// =========================================================

/// Outcome of a metadata lookup.
///
/// Mirrors the WIT's `LookupResult` variants 1:1 minus the
/// outer `Result` / `WebsiteMetadataError` layer, which the
/// wrapper logs and folds into `Unreachable`.
pub enum Metadata {
    /// Host returned cached metadata for the domain.
    Found(CacheEntry),
    /// Host reached the domain but extracted no usable metadata
    /// (no `<title>`, no parseable Open Graph, etc.). Mirrors
    /// the WIT `reachable-no-data` variant.
    NoData,
    /// Host could not reach the domain (DNS failure, connection
    /// refused, network down, ...). Mirrors the WIT `unreachable`
    /// variant. The wrapper also folds `PermissionDenied` and
    /// `InvalidDomain` errors here after logging, since they are
    /// programmer bugs that won't resolve by retrying.
    Unreachable,
    /// Cold cache, no fetch started. Only ever returned from
    /// [`lookup_cached`]; [`lookup`] fetches and never returns
    /// this.
    Pending,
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
    let result = settled(awaited::<Result<LookupResult, WebsiteMetadataError>>(started).await)?;
    Ok(metadata_of(result))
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
// Both error variants are programmer bugs that cannot recover
// at runtime — `PermissionDenied` means the gadget's manifest
// is missing the grant, `InvalidDomain` means the gadget
// passed a malformed domain string. We log loudly via the
// host so the bug surfaces in the host's log view, then fold
// to `Unreachable` so call sites don't have to plumb error
// handling through every result construction. `Unreachable`
// (rather than `NoData`) is the closer fold: errors are not
// "the host reached the domain successfully and found
// nothing," they are "the lookup never produced an answer."
// =========================================================
impl CacheEntry {
    /// An entry with the given texts, for a test that answers a lookup.
    pub fn new(title: Option<&str>, description: Option<&str>, favicon: Option<&str>) -> Self {
        Self {
            title: title.map(str::to_owned),
            description: description.map(str::to_owned),
            favicon: favicon.map(str::to_owned),
            props: Vec::new(),
        }
    }
}

fn metadata_of(result: LookupResult) -> Metadata {
    match result {
        LookupResult::Hit(entry) => Metadata::Found(entry),
        LookupResult::ReachableNoData => Metadata::NoData,
        LookupResult::Unreachable => Metadata::Unreachable,
        LookupResult::Pending => Metadata::Pending,
    }
}

fn dispatch(domain: &str) -> Metadata {
    match host::lookup(domain) {
        Ok(result) => metadata_of(result),
        Err(WebsiteMetadataError::Other(reason)) => {
            crate::error!(
                domain = domain, reason = reason;
                "website-metadata lookup failed"
            );
            Metadata::Unreachable
        }
        Err(WebsiteMetadataError::InvalidDomain(reason)) => {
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
            LookupResult::Hit(CacheEntry {
                title: None,
                description: None,
                favicon: Some("torchsnap-favicon://localhost/e.png".into()),
                props: Vec::new(),
            }),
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
        assert!(entry.props.is_empty());
    }
}
