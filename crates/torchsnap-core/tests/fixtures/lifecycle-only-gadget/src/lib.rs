// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that exports only `lifecycle`: the host must instantiate
// it, run `enable`, and answer the optional calls without a guest.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:lifecycle-only/lifecycle-only",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;

struct LifecycleOnly;

export!(LifecycleOnly);

impl LifecycleGuest for LifecycleOnly {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}
