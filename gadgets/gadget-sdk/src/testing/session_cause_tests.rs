// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn what_the_user_typed_or_ran_is_answered_with_every_effect() {
    for cause in [Cause::Open, Cause::Query, Cause::Action] {
        assert_eq!(cause.origin(), CallOrigin::ViewAnswering, "{cause:?}");
    }
}

#[test]
fn a_selection_and_an_inherited_answer_may_not_open_settings() {
    for cause in [Cause::Select, Cause::Inherited] {
        assert_eq!(cause.origin(), CallOrigin::ViewUserEvent, "{cause:?}");
        assert!(!Effect::OpenSettings.allowed_from(cause.origin()));
        assert!(Effect::CloseView.allowed_from(cause.origin()));
    }
}

#[test]
fn a_background_call_may_only_fail_or_go_back() {
    let origin = Cause::Background.origin();
    assert_eq!(origin, CallOrigin::ViewUnstampedUpdate);
    assert!(Effect::Fail("m".into()).allowed_from(origin));
    assert!(Effect::CloseView.allowed_from(origin));
    assert!(!Effect::OpenSettings.allowed_from(origin));
    assert!(!Effect::Dismiss.allowed_from(origin));
}

#[test]
fn an_extension_is_dropped_in_every_cause_as_the_host_drops_it() {
    let extension = Effect::Extension {
        kind: "x".into(),
        args: Vec::new(),
    };
    for cause in [
        Cause::Open,
        Cause::Query,
        Cause::Action,
        Cause::Select,
        Cause::Background,
        Cause::Inherited,
    ] {
        assert!(!extension.allowed_from(cause.origin()), "{cause:?}");
    }
}
