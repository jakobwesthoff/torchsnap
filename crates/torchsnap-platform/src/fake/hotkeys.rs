// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Global shortcuts of the fake: the ledger of the real platforms over an
//! operating system that refuses what a test scripted.

use std::collections::BTreeMap;

use crate::hotkey_ledger::HotkeyRegistrar;
use crate::{HotKey, HotkeyBinding, Hotkeys, PlatformError, PlatformResult, Resumed};

use super::{Fake, FakeState};

/// The OS side of the fake. It refuses the scripted accelerators and takes
/// every other one.
#[derive(Debug, Default)]
pub(super) struct FakeRegistrar {
    /// The reason of each refused accelerator, by `HotKey::id`.
    refusals: BTreeMap<u32, String>,
}

impl HotkeyRegistrar for FakeRegistrar {
    fn start(&self) -> global_hotkey::Result<()> {
        Ok(())
    }

    fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
        match self.refusals.get(&hotkey.id()) {
            // This variant shows the reason as it is, which tests compare.
            Some(reason) => Err(global_hotkey::Error::OsError(std::io::Error::other(
                reason.clone(),
            ))),
            None => Ok(()),
        }
    }

    fn unregister(&self, _hotkey: HotKey) -> global_hotkey::Result<()> {
        Ok(())
    }
}

impl FakeState {
    /// The bindings the OS holds now: the accepted set, except while
    /// paused.
    pub fn live_hotkeys(&self) -> Vec<HotkeyBinding> {
        self.hotkey_ledger.live_bindings()
    }

    pub fn hotkeys_paused(&self) -> bool {
        self.hotkey_ledger.is_paused()
    }

    /// Tests script `refused_hotkeys` by the name of a binding, the OS
    /// refuses an accelerator. Called before each judgement, since a test
    /// may change the script between two of them.
    fn script_refusals(&mut self, bindings: &[HotkeyBinding]) {
        let refusals = bindings
            .iter()
            .filter_map(|binding| {
                let reason = self.refused_hotkeys.get(&binding.key)?;
                Some((binding.accelerator.id(), reason.clone()))
            })
            .collect();
        self.hotkey_ledger.registrar_mut().refusals = refusals;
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
        state.script_refusals(&bindings);
        state.hotkey_ledger.replace(bindings)
    }

    fn pause(&self) -> PlatformResult<()> {
        let injected = self.record("Hotkeys::pause", "");
        // A pause that fails on the real platforms has paused all the
        // same, so the injected failure does not keep the ledger from it.
        let paused = self.state().hotkey_ledger.pause();
        injected.and(paused)
    }

    fn resume(&self) -> PlatformResult<Resumed> {
        self.record("Hotkeys::resume", "")?;
        let mut state = self.state();
        let wanted = state.hotkey_ledger.wanted().to_vec();
        state.script_refusals(&wanted);
        Ok(state.hotkey_ledger.resume())
    }
}
