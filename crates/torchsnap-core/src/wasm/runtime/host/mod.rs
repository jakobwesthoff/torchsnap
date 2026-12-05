// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host trait impls — one file per WIT host import
//
// Each capability owns its state sub-struct, the
// `bindings::*::Host for GadgetState` impl, any helper
// free functions and type aliases used only by that
// capability, and the corresponding setters/clearers as
// extension methods on `WasmGadgetInstance`.
//
// Tests for each capability live in the same file as the
// implementation, gated `#[cfg(test)]`. Shared test
// helpers (test runtime constructor, fixture WASM
// constants) live in the parent runtime module.
// =========================================================

pub mod assets;
pub mod clipboard;
pub mod command;
pub mod frecency;
pub mod fs;
pub mod http;
pub mod logging;
pub mod opener;
pub mod paths;
pub mod platform;
pub mod requests;
pub mod settings;
pub mod sql;
pub mod website_metadata;

use std::fmt::Display;

use crate::error::Chain;

use super::GadgetState;

impl GadgetState {
    /// Writes the host's record of a capability error that the gadget
    /// is about to receive. The WIT variant carries only the outer
    /// message, so the cause chain exists nowhere else. The record
    /// belongs to the gadget and to the operation that is calling it.
    pub(crate) fn log_cap_error(&self, target: &'static str, call: &str, error: &dyn Display) {
        if !self.console.enabled() {
            return;
        }
        let log = self.console.with_op(self.current_op);
        crate::record!(log, Warn, target; "{call} failed: {error}");
    }

    /// Passes `result` on and records its error with its whole chain.
    pub(crate) fn logged<T, E: std::error::Error + 'static>(
        &self,
        target: &'static str,
        call: &str,
        result: Result<T, E>,
    ) -> Result<T, E> {
        if let Err(error) = &result {
            self.log_cap_error(target, call, &Chain(error));
        }
        result
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Arc;

    use crate::caps::ProvisionedCaps;
    use crate::console::{Collector, Level, Record};

    use super::GadgetState;

    /// The operation id the records of `state_with_console` carry.
    pub(crate) const OP: u64 = 41;

    /// A state whose console collects and writes as "test-gadget" under
    /// the operation `OP`.
    pub(crate) fn state_with_console(collector: &Collector) -> GadgetState {
        GadgetState {
            console: collector.log().for_gadget("test-gadget"),
            current_op: Some(OP),
            ..GadgetState::default_for_test()
        }
    }

    /// Changes the capabilities of a state that owns them alone.
    pub(crate) fn edit_caps(state: &mut GadgetState, edit: impl FnOnce(&mut ProvisionedCaps)) {
        edit(Arc::get_mut(&mut state.caps).expect("a fresh test state owns its caps"));
    }

    /// The failure records of one capability, oldest first.
    pub(crate) fn failures(collector: &Collector, target: &str) -> Vec<Arc<Record>> {
        collector
            .records()
            .into_iter()
            .filter(|record| record.target == target && record.level == Level::Warn)
            .collect()
    }
}
