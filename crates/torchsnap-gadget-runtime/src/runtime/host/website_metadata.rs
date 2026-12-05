// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Website-metadata host import
//
// Thin shim over the host's shared `WebsiteMetadataCap`.
// The cap wraps the shared service that handles caching,
// single-flight coalescing, negative-caching, and favicon
// storage. The shim's job is permission gating (via the
// Option on `ProvisionedCaps.website_metadata`) and type
// translation across the WIT boundary.
// =========================================================

use crate::bindings;
use torchsnap_caps::WebsiteMetadataCapError;
use torchsnap_host_api::commands::types::EntryIcon;
use torchsnap_network::website_metadata::LookupResult;

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work};
use super::requests::busy;
use crate::bindings::torchsnap::host::requests::{RequestId, StartError};

pub(super) const TARGET: &str = "gadget.cap.website-metadata";

/// What the gadget and the record say when the manifest declares no
/// website-metadata permission.
pub(super) const NOT_DECLARED: &str =
    "gadget manifest does not declare permissions.website-metadata = true";

impl bindings::torchsnap::host::website_metadata::Host for GadgetState {
    fn lookup(
        &mut self,
        domain: String,
    ) -> Result<
        bindings::torchsnap::host::website_metadata::LookupResult,
        bindings::torchsnap::host::website_metadata::WebsiteMetadataError,
    > {
        use bindings::torchsnap::host::website_metadata::WebsiteMetadataError as WitError;

        let Some(cap) = self.caps.website_metadata.as_ref() else {
            self.log_cap_error(TARGET, "lookup", &NOT_DECLARED);
            return Err(WitError::Other(NOT_DECLARED.into()));
        };

        self.logged(TARGET, "lookup", cap.lookup_cached(&domain))
            .map(bindings::torchsnap::host::website_metadata::LookupResult::from)
            .map_err(WitError::from)
    }

    fn start_fetch(&mut self, domain: String) -> Result<RequestId, StartError> {
        use bindings::torchsnap::host::website_metadata::WebsiteMetadataError as WitError;

        let (table, owner) = self.table_for_start()?;
        let Some(cap) = self.caps.website_metadata.clone() else {
            debug_assert!(
                false,
                "the gate refuses an import of `website-metadata` without the grant"
            );
            self.log_cap_error(TARGET, "start", &NOT_DECLARED);
            return Err(StartError::Other(NOT_DECLARED.to_owned()));
        };
        let started = cap.fetch_async(&domain);
        let future = match self.logged(TARGET, "start", started) {
            Ok(future) => future,
            // The domain is judged when the fetch starts, so a refusal here
            // is the input's fault whichever case names it.
            Err(error @ WebsiteMetadataCapError::InvalidDomain(_)) => {
                return Err(StartError::InvalidArgument(error.to_string()));
            }
        };
        let work = Work {
            kind: Kind::Metadata,
            future: Box::pin(async move {
                Outcome::Metadata(
                    future
                        .await
                        .map(bindings::torchsnap::host::website_metadata::LookupResult::from)
                        .map_err(WitError::from),
                )
            }),
            stop: Stop::RunsOn,
        };
        table.start(work, self.call_stamp, owner).map_err(busy)
    }

    fn take_fetch(
        &mut self,
        request: RequestId,
    ) -> Option<
        Result<
            bindings::torchsnap::host::website_metadata::LookupResult,
            bindings::torchsnap::host::website_metadata::WebsiteMetadataError,
        >,
    > {
        match self.table_for_take()?.take(request, Kind::Metadata)? {
            Outcome::Metadata(result) => Some(result),
            _ => None,
        }
    }
}

// =========================================================
// Type conversions
// =========================================================

impl From<LookupResult> for bindings::torchsnap::host::website_metadata::LookupResult {
    fn from(result: LookupResult) -> Self {
        use bindings::torchsnap::host::website_metadata::{CacheEntry, LookupResult as WitResult};
        match result {
            LookupResult::Hit(meta) => WitResult::Hit(CacheEntry {
                title: meta.title,
                description: meta.description,
                // The host's stand-in icon for a site without a favicon is
                // no reference the gadget could use.
                favicon: match meta.favicon {
                    EntryIcon::AssetIcon(reference) => Some(reference),
                    _ => None,
                },
                props: Vec::new(),
            }),
            LookupResult::ReachableNoData => WitResult::ReachableNoData,
            LookupResult::Unreachable => WitResult::Unreachable,
            LookupResult::Pending => WitResult::Pending,
        }
    }
}

impl From<WebsiteMetadataCapError>
    for bindings::torchsnap::host::website_metadata::WebsiteMetadataError
{
    fn from(err: WebsiteMetadataCapError) -> Self {
        match err {
            WebsiteMetadataCapError::InvalidDomain(d) => Self::InvalidDomain(d),
        }
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "website_metadata_tests.rs"]
mod tests;
