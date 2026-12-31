// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// ClipboardWatchCap
//
// What `clipboard-watch = true` in the manifest grants: the
// gadget hears of every copy the user makes and may take its
// content. All gadgets share one watch and one queue of
// copies, which `ClipboardWatchService` keeps. The cap is the
// gadget's own end of it.
// =========================================================

use std::sync::Arc;

use torchsnap_gadget_manifest::GadgetId;

use crate::clipboard_watch::{ClipboardSubscription, ClipboardWatchService, SharedChange};
use crate::host_api::gadget_status::HostNotes;

pub struct ClipboardWatchCap {
    service: Arc<ClipboardWatchService>,
    gadget: GadgetId,
}

impl ClipboardWatchCap {
    pub fn new(service: Arc<ClipboardWatchService>, gadget: GadgetId) -> Self {
        Self { service, gadget }
    }

    /// Subscribes the gadget, which has no subscription at this moment.
    /// `changed` gets the number of the copy its event stands for.
    pub fn subscribe(
        &self,
        notes: Option<HostNotes>,
        changed: Arc<dyn Fn(u64) + Send + Sync>,
    ) -> ClipboardSubscription {
        self.service.subscribe(self.gadget.clone(), notes, changed)
    }

    /// The oldest copy the gadget still needs.
    pub fn take(&self) -> Option<Arc<SharedChange>> {
        self.service.take(&self.gadget)
    }

    /// The gadget has had its chance at every copy up to number `through`.
    pub fn settle(&self, through: u64) {
        self.service.settle(&self.gadget, through);
    }
}
