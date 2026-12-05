// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component without `lifecycle`: the host must refuse it and name the
// missing interface.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:no-lifecycle/no-lifecycle",
    generate_all,
});

use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

struct NoLifecycle;

export!(NoLifecycle);

impl TasksGuest for NoLifecycle {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}
