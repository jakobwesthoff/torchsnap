// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use gpui::TestAppContext;
use torchsnap_platform::Platform;

use super::*;
use crate::adapters::core::SettingsRecovery;
use crate::test_support::gadgets::FakeGadgets;
use crate::test_support::settings::FakeSettings;

fn init_models(cx: &mut TestAppContext) -> Option<PathBuf> {
    cx.update(|cx| {
        cx.set_global(AppState::new(Platform::unsupported()));
        init(FakeSettings::new([]), FakeGadgets::new(Vec::new()), cx);
        let session = crate::app::app_state::models(cx).launcher_session;
        session
            .read(cx)
            .settings_recovery()
            .map(std::path::Path::to_owned)
    })
}

#[gpui::test]
fn the_session_starts_with_the_recovery_of_the_open_store_step(cx: &mut TestAppContext) {
    let moved = PathBuf::from("/data/settings.json.broken-20261117-101500");
    cx.update(|cx| cx.set_global(SettingsRecovery(moved.clone())));

    assert_eq!(init_models(cx), Some(moved));
}

#[gpui::test]
fn a_successful_save_makes_a_dismissed_save_failure_show_again(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(AppState::new(Platform::unsupported()));
        init(FakeSettings::new([]), FakeGadgets::new(Vec::new()), cx);
        let models = crate::app::app_state::models(cx);
        models.launcher_session.update(cx, |session, cx| {
            session.set_save_failure_dismissed(true, cx)
        });
        models
            .settings
            .update(cx, |_, cx| cx.emit(settings::SettingsSaved));
    });
    let dismissed = cx.update(|cx| {
        crate::app::app_state::models(cx)
            .launcher_session
            .read(cx)
            .save_failure_dismissed()
    });
    assert!(!dismissed, "the end of a failure resets the dismissal");
}

#[gpui::test]
fn a_gadget_that_no_longer_fails_leaves_the_dismissed_ones_without_a_launcher(
    cx: &mut TestAppContext,
) {
    let fake = FakeGadgets::new(Vec::new());
    fake.set_failures([("calculator", "boom"), ("bangs", "boom")]);
    fake.set_crashes([("weather", "wasm trap")]);
    let handle = fake.clone();
    cx.update(|cx| {
        cx.set_global(AppState::new(Platform::unsupported()));
        init(FakeSettings::new([]), handle, cx);
        let session = crate::app::app_state::models(cx).launcher_session;
        session.update(cx, |session, cx| {
            let keys = ["calculator", "bangs", "crash:weather"];
            session.set_dismissed_gadgets(keys.map(str::to_owned).to_vec(), cx);
        });
    });

    fake.set_failures([("bangs", "boom")]);
    cx.run_until_parked();
    let dismissed = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let session = crate::app::app_state::models(cx).launcher_session;
            session.read(cx).dismissed_gadgets().to_vec()
        })
    };
    assert_eq!(dismissed(cx), ["bangs", "crash:weather"]);

    fake.set_crashes([]);
    cx.run_until_parked();
    assert_eq!(dismissed(cx), ["bangs"]);
}

#[gpui::test]
fn without_a_recovery_the_session_has_none(cx: &mut TestAppContext) {
    assert_eq!(init_models(cx), None);
}
