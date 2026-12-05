// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// PathResolverCap
//
// Wraps an `Arc<dyn PathResolver>` to provide runtime
// `${...}` variable resolution as a capability. WASM gadgets
// access this through the `paths::resolve` host import;
// native gadgets can use it directly if they need variable
// substitution at runtime.
//
// The cap delegates through the `PathResolver` trait — it
// does not know or care about the concrete type behind the
// trait object.
// =========================================================

use std::path::Path;
use std::sync::Arc;

use torchsnap_base::paths::{PathResolver, ResolveError};

pub struct PathResolverCap {
    resolver: Arc<dyn PathResolver + Send + Sync>,
}

impl PathResolverCap {
    pub fn new(resolver: Arc<dyn PathResolver + Send + Sync>) -> Self {
        Self { resolver }
    }

    pub fn substitute_variables(&self, template: &str) -> Result<String, ResolveError> {
        self.resolver.substitute_variables(template)
    }

    // Delegates alongside `substitute_variables` and `resolve`; this one
    // is exercised only by this module's tests.
    #[allow(dead_code)]
    pub fn is_recognized(&self, name: &str) -> bool {
        self.resolver.is_recognized(name)
    }

    pub fn resolve(&self, name: &str) -> Option<&Path> {
        self.resolver.resolve(name)
    }
}

#[cfg(test)]
#[path = "path_resolver_tests.rs"]
mod tests;
