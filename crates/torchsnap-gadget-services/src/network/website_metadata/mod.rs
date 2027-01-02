// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Website Metadata Service
//
// Host-level shared service that fetches, caches, and serves
// website metadata (title, description, favicon) to gadgets.
//
// Two access modes via `lookup(domain, mode)`:
//
// - `LookupMode::Blocking` — waits until the host has an
//   answer (cache hit, fresh fetch, or coalesced in-flight
//   request). A gadget's `start-metadata` runs it on the
//   blocking pool.
//
// - `LookupMode::CacheOnly` — returns cached data instantly,
//   or `Pending` and fetches nothing. A gadget's `lookup` is
//   this mode, safe on hot paths like per-keystroke search.
//
// Favicon images are stored as files via `FaviconStore` (rasters
// converted to WebP, SVGs stored as-is). Page metadata is cached
// in SQLite under $APPCACHE with configurable TTL. Failed fetches
// (unreachable domains) are held in an in-memory negative cache
// for 30 minutes to avoid repeated network attempts.
// =========================================================

mod cache;
pub mod favicon_ref;
pub mod favicon_store;
mod fetch;
mod html_fields;
mod metadata;
mod service;

pub use service::{
    LookupError, LookupMode, LookupResult, WebsiteMetadata, WebsiteMetadataService, validate_domain,
};
