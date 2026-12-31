// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

/// A hold that stayed would lift the call's limit for the rest of the
/// call.
#[test]
fn a_hold_that_drops_in_an_unwind_lets_the_clock_go_on() {
    let t0 = Instant::now();
    let clock = CallClock::started(t0);

    let unwound = catch_unwind(AssertUnwindSafe(|| {
        let _held = clock.hold(t0);
        panic!("what held the clock fails");
    }));

    assert!(unwound.is_err());
    // The drop ended the hold at the real time, moments after `t0`.
    let later = clock.elapsed(t0 + Duration::from_secs(60));
    assert!(later > Duration::from_secs(30), "{later:?}");
}
