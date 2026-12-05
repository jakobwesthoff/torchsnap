// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component whose `search` export has the host's interface name and
// another type: the host must refuse it and name the interface.

wit_bindgen::generate!({
    path: "wit",
    world: "changed",
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, ScoredEntry};

struct ChangedType;

export!(ChangedType);

impl LifecycleGuest for ChangedType {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SearchGuest for ChangedType {
    fn search(_query: String, _matched_prefix: Option<String>) -> Vec<ScoredEntry> {
        Vec::new()
    }
}
