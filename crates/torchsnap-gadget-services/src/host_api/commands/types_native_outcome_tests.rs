// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn native_outcome_constructors_set_effects_and_host_share() {
    let cases = [
        (NativeOutcome::none(), vec![], None),
        (NativeOutcome::dismiss(), vec![Effect::Dismiss], None),
        (
            NativeOutcome::open_settings(),
            vec![Effect::OpenSettings],
            None,
        ),
        (
            NativeOutcome::open_view("history"),
            vec![Effect::OpenView(ViewRequest::named("history"))],
            None,
        ),
        (NativeOutcome::quit(), vec![], Some(HostEffect::Quit)),
        (
            NativeOutcome::show_settings(),
            vec![],
            Some(HostEffect::ShowSettings),
        ),
        (
            NativeOutcome::show_devtools(),
            vec![],
            Some(HostEffect::ShowDevtools),
        ),
        (
            NativeOutcome::check_for_updates(),
            vec![],
            Some(HostEffect::CheckForUpdates),
        ),
    ];
    for (outcome, effects, host) in cases {
        assert_eq!(outcome.effects, effects);
        assert_eq!(outcome.host, host);
    }
}
