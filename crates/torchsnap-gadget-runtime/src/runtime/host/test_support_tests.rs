// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_base::console::{Collector, Level, Record};
use torchsnap_gadget_services::caps::ProvisionedCaps;

use super::GadgetState;
use crate::runtime::requests::Stamp;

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

/// The stamp of a user interaction that happened `age` ago.
pub(crate) fn stamp_aged(age: Duration) -> Stamp {
    Stamp {
        value: 1,
        user_event_at: Instant::now()
            .checked_sub(age)
            .expect("the clock has run for longer than the age"),
    }
}

/// Runs `call` without a user interaction and with ones of several ages,
/// and expects only the ones of the last 30 s to pass. `call` answers
/// whether the host refused it with "needs a user action".
pub(crate) fn assert_needs_a_recent_user_action(
    mut state: GadgetState,
    mut refused: impl FnMut(&mut GadgetState) -> bool,
) {
    for (age, expected) in [
        (None, true),
        (Some(Duration::ZERO), false),
        (Some(Duration::from_secs(29)), false),
        (Some(Duration::from_secs(31)), true),
    ] {
        state.call_stamp = age.map(stamp_aged);
        assert_eq!(refused(&mut state), expected, "an action {age:?} ago");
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
