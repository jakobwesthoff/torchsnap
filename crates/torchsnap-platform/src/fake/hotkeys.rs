// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use crate::{HotkeyBinding, Hotkeys, PlatformError, PlatformResult};

use super::{Fake, FakeState};

impl FakeState {
    /// The bindings the OS holds now: the stored set, except while paused.
    pub fn live_hotkeys(&self) -> &[HotkeyBinding] {
        if self.hotkeys_paused {
            &[]
        } else {
            &self.hotkeys
        }
    }

    /// Drops the bindings listed in `refused_hotkeys` from the stored set
    /// and returns them with the reason of `operation`.
    fn refuse_hotkeys(&mut self, operation: &'static str) -> BTreeMap<String, PlatformError> {
        let refused: BTreeMap<String, PlatformError> = self
            .hotkeys
            .iter()
            .filter_map(|binding| {
                let reason = self.refused_hotkeys.get(&binding.key)?;
                let error = PlatformError::failed(operation, reason.clone());
                Some((binding.key.clone(), error))
            })
            .collect();
        self.hotkeys
            .retain(|binding| !refused.contains_key(&binding.key));
        refused
    }
}

impl Hotkeys for Fake {
    fn replace(&self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        let keys: Vec<&str> = bindings
            .iter()
            .map(|binding| binding.key.as_str())
            .collect();
        // A refused registration is the result, not a failure of the call.
        self.record_infallible("Hotkeys::replace", keys.join(","));
        let mut state = self.state();
        state.hotkeys = bindings;
        // While paused the OS is not asked, so the whole set is kept and
        // `resume` judges it.
        if state.hotkeys_paused {
            return BTreeMap::new();
        }
        state.refuse_hotkeys("Hotkeys::replace")
    }
    fn pause(&self) -> PlatformResult<()> {
        self.record("Hotkeys::pause", "")?;
        self.state().hotkeys_paused = true;
        Ok(())
    }
    fn resume(&self) -> PlatformResult<BTreeMap<String, PlatformError>> {
        self.record("Hotkeys::resume", "")?;
        let mut state = self.state();
        if !state.hotkeys_paused {
            return Ok(BTreeMap::new());
        }
        state.hotkeys_paused = false;
        Ok(state.refuse_hotkeys("Hotkeys::resume"))
    }
}
