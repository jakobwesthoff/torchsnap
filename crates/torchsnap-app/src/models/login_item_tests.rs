// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{AppContext as _, TestAppContext};
use torchsnap_base::error::find_source;
use torchsnap_platform::fake::Fake;

use super::*;

fn model(fake: &Fake, cx: &mut TestAppContext) -> gpui::Entity<LoginItemModel> {
    let login_item = fake.platform().login_item;
    let model = cx.update(|cx| cx.new(|cx| LoginItemModel::on_test_executor(login_item, cx)));
    cx.run_until_parked();
    model
}

#[gpui::test]
fn a_refused_change_keeps_the_platform_error_as_the_cause(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("LoginItem::set_enabled");
    let model = model(&fake, cx);

    model.update(cx, |model, cx| model.set(true, cx));
    cx.run_until_parked();

    model.read_with(cx, |model, _| {
        let error = model.error().expect("the refusal is kept");
        assert!(find_source::<PlatformError>(&***error).is_some());
        assert!(error.to_string().starts_with("LoginItem::set_enabled"));
    });
}

#[gpui::test]
fn a_refused_change_is_worded_for_the_user_until_the_next_change(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let model = model(&fake, cx);
    assert_eq!(
        model.read_with(cx, |model, _| model.failure_sentence()),
        None
    );

    fake.fail("LoginItem::set_enabled");
    model.update(cx, |model, cx| model.set(true, cx));
    cx.run_until_parked();
    let (sentence, error) = model.read_with(cx, |model, _| {
        (model.failure_sentence(), model.error().cloned())
    });
    let error = error.expect("the refusal is kept");
    assert_eq!(
        sentence,
        Some(format!("Launch at login could not be changed: {error}")),
        "the sentence the General page words the same way"
    );

    fake.state().failing.remove("LoginItem::set_enabled");
    model.update(cx, |model, cx| model.set(true, cx));
    cx.run_until_parked();
    assert_eq!(
        model.read_with(cx, |model, _| model.failure_sentence()),
        None
    );
}

#[test]
fn a_bridge_failure_is_worded_not_dumped_as_debug() {
    let result: Result<Result<(), PlatformError>, BridgeError> = Err(BridgeError::TimedOut);

    let error = flatten(result).expect_err("the bridge failed");

    assert_eq!(error.to_string(), "the app did not answer in time");
}
