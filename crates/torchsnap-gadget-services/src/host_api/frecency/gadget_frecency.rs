// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// GadgetFrecency — gadget-scoped frecency wrapper
//
// Same pattern as GadgetSettings: binds the gadget_id at
// construction so gadgets cannot access other gadgets'
// frecency data.
// =========================================================

use std::sync::Arc;

use torchsnap_gadget_manifest::GadgetId;

use super::{FrecencyItem, FrecencyStore};

/// Gadget-scoped view of the [`FrecencyStore`].
///
/// Binds `gadget_id` at construction — gadgets cannot access
/// other gadgets' frecency data. A gadget gets it as the frecency
/// capability of its `ProvisionedCaps`.
#[derive(Clone)]
pub struct GadgetFrecency {
    store: Arc<FrecencyStore>,
    gadget_id: GadgetId,
}

impl GadgetFrecency {
    pub fn new(store: Arc<FrecencyStore>, gadget_id: &GadgetId) -> Self {
        Self {
            store,
            gadget_id: gadget_id.clone(),
        }
    }

    /// Return the top-N most frequently/recently used items.
    pub fn top_items(&self, view: Option<&str>, limit: usize) -> Vec<FrecencyItem> {
        self.store.top_items(&self.gadget_id, view, limit)
    }

    /// Whether frecency tracking is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.store.is_enabled()
    }
}
