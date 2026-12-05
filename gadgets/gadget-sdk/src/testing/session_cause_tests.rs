// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn what_the_user_typed_or_ran_is_answered_with_every_effect() {
    for cause in [Cause::Open, Cause::Query, Cause::Action] {
        assert_eq!(cause.standing(), Standing::ViewAnswering, "{cause:?}");
    }
}

#[test]
fn a_selection_and_an_inherited_answer_may_not_open_settings() {
    for cause in [Cause::Select, Cause::Inherited] {
        assert_eq!(cause.standing(), Standing::ViewUserEvent, "{cause:?}");
        assert!(!Effect::OpenSettings.honoured_in(cause.standing()));
        assert!(Effect::CloseView.honoured_in(cause.standing()));
    }
}

#[test]
fn a_background_call_may_only_show_a_message_or_go_back() {
    let standing = Cause::Background.standing();
    assert_eq!(standing, Standing::ViewUnstampedUpdate);
    assert!(Effect::ShowMessage("m".into()).honoured_in(standing));
    assert!(Effect::CloseView.honoured_in(standing));
    assert!(!Effect::OpenSettings.honoured_in(standing));
    assert!(!Effect::Dismiss.honoured_in(standing));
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
        assert!(!extension.honoured_in(cause.standing()), "{cause:?}");
    }
}
