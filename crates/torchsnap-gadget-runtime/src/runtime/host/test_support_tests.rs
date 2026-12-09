// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use torchsnap_base::console::{Collector, Level, Record};
use torchsnap_gadget_services::caps::ProvisionedCaps;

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
