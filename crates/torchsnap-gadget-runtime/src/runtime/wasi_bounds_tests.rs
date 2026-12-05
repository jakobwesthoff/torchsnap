// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_wait_of_a_call_that_cannot_be_turned_off_ends_with_its_result() {
    let mut state = GadgetState::default_for_test();
    assert!(state.budget.abort_signal().is_none());

    let ready = wait_within_the_limit(&mut state, |_| Box::pin(async { Ok(7) }))
        .expect("the wait ends before any limit");

    assert_eq!(ready, 7);
}
