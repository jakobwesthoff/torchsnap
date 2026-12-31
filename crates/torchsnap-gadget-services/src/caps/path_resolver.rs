// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// PathResolverCap
//
// Runtime `${...}` variable resolution as a capability. Gadgets
// reach it through the `paths::resolve` host import.
// =========================================================

use torchsnap_base::paths::{GadgetPaths, PathResolver, ResolveError};

pub struct PathResolverCap {
    paths: GadgetPaths,
}

impl PathResolverCap {
    pub fn new(paths: GadgetPaths) -> Self {
        Self { paths }
    }

    pub fn substitute_variables(&self, template: &str) -> Result<String, ResolveError> {
        self.paths.substitute_variables(template)
    }
}

#[cfg(test)]
#[path = "path_resolver_tests.rs"]
mod tests;
