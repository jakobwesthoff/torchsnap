// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that exports `lifecycle` and `shortcuts`. The press of
// `open-settings` answers with the `open-settings` effect.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:shortcuts-only/shortcuts-only",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use torchsnap::gadget::ui_types::Effect;

struct ShortcutsOnly;

export!(ShortcutsOnly);

impl LifecycleGuest for ShortcutsOnly {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl ShortcutsGuest for ShortcutsOnly {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        match id.as_str() {
            "open-settings" => Ok(vec![Effect::OpenSettings]),
            other => Err(format!("unknown shortcut {other}")),
        }
    }
}
