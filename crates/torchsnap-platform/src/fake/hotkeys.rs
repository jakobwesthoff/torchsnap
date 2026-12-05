// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use crate::{HotkeyBinding, Hotkeys, PlatformError, PlatformResult};

use super::Fake;

impl Hotkeys for Fake {
    fn replace(&self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        let keys: Vec<&str> = bindings
            .iter()
            .map(|binding| binding.key.as_str())
            .collect();
        // A refused registration is the result, not a failure of the call.
        self.record_infallible("Hotkeys::replace", keys.join(","));
        let mut state = self.state();
        let refused: BTreeMap<String, PlatformError> = bindings
            .iter()
            .filter_map(|binding| {
                let reason = state.refused_hotkeys.get(&binding.key)?;
                let error = PlatformError::failed("Hotkeys::replace", reason.clone());
                Some((binding.key.clone(), error))
            })
            .collect();
        state.hotkeys = bindings
            .into_iter()
            .filter(|binding| !refused.contains_key(&binding.key))
            .collect();
        refused
    }
    fn pause(&self) -> PlatformResult<()> {
        self.record("Hotkeys::pause", "")?;
        self.state().hotkeys_paused = true;
        Ok(())
    }
    fn resume(&self) -> PlatformResult<()> {
        self.record("Hotkeys::resume", "")?;
        self.state().hotkeys_paused = false;
        Ok(())
    }
}
