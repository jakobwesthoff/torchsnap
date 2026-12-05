// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use super::source::GadgetSource;

// =========================================================
// Gadget Source Registry
// =========================================================

/// Shared registry mapping gadget IDs to their sources.
/// Populated during gadget loading, read by the protocol
/// handler on every asset request.
pub type GadgetSourceRegistry = Arc<RwLock<HashMap<String, Arc<dyn GadgetSource>>>>;

/// Create an empty registry.
pub fn new_registry() -> GadgetSourceRegistry {
    Arc::new(RwLock::new(HashMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_registry_is_empty() {
        assert!(new_registry().read().expect("not poisoned").is_empty());
    }
}
