// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WebsiteMetadataCap
//
// Thin capability wrapping the shared WebsiteMetadataService.
// If this cap is present, the gadget declared
// `permissions.website-metadata = true`. The binary gate is
// encoded by the Option on ProvisionedCaps — no internal
// `enabled` flag needed.
// =========================================================

use std::sync::Arc;

use torchsnap_network::website_metadata::{
    LookupError, LookupMode, LookupResult, WebsiteMetadataService, validate_domain,
};

#[derive(Debug, thiserror::Error)]
pub enum WebsiteMetadataCapError {
    #[error("invalid domain: {0}")]
    InvalidDomain(String),
}

impl From<LookupError> for WebsiteMetadataCapError {
    fn from(error: LookupError) -> Self {
        match error {
            LookupError::InvalidDomain(domain) => Self::InvalidDomain(domain),
        }
    }
}

pub struct WebsiteMetadataCap {
    service: Arc<WebsiteMetadataService>,
}

impl WebsiteMetadataCap {
    pub fn new(service: Arc<WebsiteMetadataService>) -> Self {
        Self { service }
    }

    /// The cache answer for `domain`. A cold miss is `Pending` and starts
    /// no fetch: `fetch_async` is the only way a gadget causes one.
    pub fn lookup_cached(&self, domain: &str) -> Result<LookupResult, WebsiteMetadataCapError> {
        self.service
            .lookup(domain, LookupMode::CacheOnly)
            .map_err(WebsiteMetadataCapError::from)
    }

    /// Starts a fetch for `domain`. A malformed domain is refused here,
    /// before any work is queued. The future answers from the cache or
    /// fetches, coalesced with any fetch of the same domain already in
    /// flight. Dropping it does not stop a fetch that already runs: it
    /// ends by the service's own timeouts and fills the cache.
    pub fn fetch_async(
        &self,
        domain: &str,
    ) -> Result<
        impl Future<Output = Result<LookupResult, WebsiteMetadataCapError>> + Send + 'static,
        WebsiteMetadataCapError,
    > {
        validate_domain(domain)?;
        let service = Arc::clone(&self.service);
        let domain = domain.to_owned();
        Ok(async move {
            let work = torchsnap_base::runtime::spawn_blocking(move || {
                service.lookup(&domain, LookupMode::Blocking)
            });
            match work.await {
                Ok(result) => result.map_err(WebsiteMetadataCapError::from),
                // The blocking task panicked or the runtime is shutting
                // down, so no answer exists. The WIT error has no case for
                // it, and a gadget treats an unreachable domain the same
                // way: no metadata.
                Err(_) => Ok(LookupResult::Unreachable),
            }
        })
    }
}

#[cfg(test)]
#[path = "website_metadata_tests.rs"]
mod tests;
