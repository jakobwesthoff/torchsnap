// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component whose `lifecycle` export has the host's interface name and
// another type: the host must refuse it and name the interface.

wit_bindgen::generate!({
    path: "wit",
    world: "changed",
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;

struct ChangedLifecycle;

export!(ChangedLifecycle);

impl LifecycleGuest for ChangedLifecycle {
    fn enable() -> Result<(), u32> {
        Ok(())
    }

    fn disable() {}
}
