// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use crate::{HotkeyBinding, Hotkeys, PlatformError, PlatformResult, Resumed};

use super::{Fake, FakeState};

impl FakeState {
    /// The bindings the OS holds now: the accepted set, except while
    /// paused.
    pub fn live_hotkeys(&self) -> &[HotkeyBinding] {
        if self.hotkeys_paused {
            &[]
        } else {
            &self.hotkeys
        }
    }

    /// Registers the wanted set against `refused_hotkeys`. Returns the
    /// refusals and the keys an earlier judgement refused that work now.
    fn judge_hotkeys(
        &mut self,
        operation: &'static str,
    ) -> (BTreeMap<String, PlatformError>, Vec<String>) {
        let before = std::mem::take(&mut self.hotkeys_refusals);
        for binding in &self.hotkeys_wanted {
            if let Some(reason) = self.refused_hotkeys.get(&binding.key) {
                self.hotkeys_refusals
                    .insert(binding.key.clone(), (binding.accelerator, reason.clone()));
            }
        }
        self.hotkeys = self
            .hotkeys_wanted
            .iter()
            .filter(|binding| !self.hotkeys_refusals.contains_key(&binding.key))
            .cloned()
            .collect();
        let recovered = before
            .into_keys()
            .filter(|key| !self.hotkeys_refusals.contains_key(key))
            .collect();
        (self.refusals(operation), recovered)
    }

    fn refusals(&self, operation: &'static str) -> BTreeMap<String, PlatformError> {
        self.hotkeys_refusals
            .iter()
            .map(|(key, (_, reason))| {
                (
                    key.clone(),
                    PlatformError::failed(operation, reason.clone()),
                )
            })
            .collect()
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
        state.hotkeys_wanted = bindings;
        // While paused the OS is not asked: a key refused before keeps its
        // refusal while its accelerator is unchanged, and the rest waits
        // for `resume`.
        if state.hotkeys_paused {
            let wanted = state.hotkeys_wanted.clone();
            state.hotkeys_refusals.retain(|key, (accelerator, _)| {
                wanted
                    .iter()
                    .any(|binding| binding.key == *key && binding.accelerator == *accelerator)
            });
            return state.refusals("Hotkeys::replace");
        }
        state.judge_hotkeys("Hotkeys::replace").0
    }
    fn pause(&self) -> PlatformResult<()> {
        self.record("Hotkeys::pause", "")?;
        self.state().hotkeys_paused = true;
        Ok(())
    }
    fn resume(&self) -> PlatformResult<Resumed> {
        self.record("Hotkeys::resume", "")?;
        let mut state = self.state();
        if !state.hotkeys_paused {
            return Ok(Resumed::default());
        }
        state.hotkeys_paused = false;
        let (refused, recovered) = state.judge_hotkeys("Hotkeys::resume");
        Ok(Resumed { refused, recovered })
    }
}
