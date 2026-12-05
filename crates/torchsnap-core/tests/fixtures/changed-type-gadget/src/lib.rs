// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component whose `query` export has the host's interface name and
// another type: the host must refuse it and name the interface.

wit_bindgen::generate!({
    path: "wit",
    world: "changed",
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, ScoredEntry};

struct ChangedType;

export!(ChangedType);

impl LifecycleGuest for ChangedType {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for ChangedType {
    fn answer(_query: String, _matched_prefix: Option<String>) -> Vec<ScoredEntry> {
        Vec::new()
    }
}
