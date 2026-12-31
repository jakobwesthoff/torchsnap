// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn action_outcome_constructors_set_their_effects() {
    let cases = [
        (ActionOutcome::none(), vec![]),
        (ActionOutcome::dismiss(), vec![Effect::Dismiss]),
        (ActionOutcome::open_settings(), vec![Effect::OpenSettings]),
        (
            ActionOutcome::open_view("history"),
            vec![Effect::OpenView(ViewRequest::named("history"))],
        ),
    ];
    for (outcome, effects) in cases {
        assert_eq!(outcome.effects, effects);
    }
}
