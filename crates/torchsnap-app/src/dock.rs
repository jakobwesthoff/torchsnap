// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether Torchsnap shows in the Dock. The `showInDock` setting decides
//! the activation policy: on is a Regular app (Dock icon, Cmd+Tab entry),
//! off is the Accessory app the launcher normally is.

use std::rc::Rc;

use gpui::{App, Entity, Global};
use torchsnap_core::settings::keys::ShowInDock;
use torchsnap_platform::{MainThreadPlatform, NativeWindow};

use crate::models::settings::SettingsModel;
use crate::shell::present;

/// What the app asked the platform for. The start-up phase of
/// `platform::init` reads it when it ends, so a phase that ran into a
/// switched-on Dock does not drop the app back to Accessory.
struct DockState {
    shown: bool,
}

impl Global for DockState {}

/// Whether the app is in the Dock: the value of the setting the policy
/// follows. `false` before [`init`] ran.
pub fn shown(cx: &App) -> bool {
    cx.try_global::<DockState>()
        .is_some_and(|state| state.shown)
}

/// Applies the setting and follows it. Without the models or the
/// main-thread platform the app stays Accessory.
pub fn init(cx: &mut App) {
    let Some(platform) = MainThreadPlatform::current() else {
        log::error!("the Dock setting cannot be followed: no main-thread platform");
        return;
    };
    let Some(settings) = crate::tray::settings_model(cx) else {
        log::error!("the Dock setting cannot be followed: no settings model");
        return;
    };
    start(platform.window, settings, cx);
}

/// With the switch off the policy is left alone at start: the app is
/// Accessory already, and `platform::init`'s start-up phase has just made
/// it Regular for a moment. An Accessory call here would cut that phase
/// to zero, which window managers do not notice.
pub(crate) fn start(window: Rc<dyn NativeWindow>, settings: Entity<SettingsModel>, cx: &mut App) {
    let wanted = settings.read(cx).get::<ShowInDock>();
    cx.set_global(DockState { shown: wanted });
    if wanted {
        window.set_regular_activation(true);
    }
    cx.observe(&settings, move |settings, cx| {
        follow(&*window, &settings, cx)
    })
    .detach();
}

/// Brings the policy in line with the setting after any change of the
/// settings model; a change of another key finds the policy as it was.
fn follow(window: &dyn NativeWindow, settings: &Entity<SettingsModel>, cx: &mut App) {
    let wanted = settings.read(cx).get::<ShowInDock>();
    let Some(state) = cx.try_global::<DockState>() else {
        return;
    };
    if state.shown == wanted {
        return;
    }
    cx.global_mut::<DockState>().shown = wanted;
    window.set_regular_activation(wanted);
    // An app that becomes Regular while it is active gets no menu bar
    // until it is activated again.
    if wanted {
        present::activate_app(cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use serde_json::json;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::test_support::settings::{FakeSettings, settings_model};

    const REGULAR: &str = "NativeWindow::set_regular_activation true";
    const ACCESSORY: &str = "NativeWindow::set_regular_activation false";

    /// The Dock follower started over a settings model that holds `stored`.
    fn started(
        stored: &[(&'static str, serde_json::Value)],
        cx: &mut TestAppContext,
    ) -> (Fake, Entity<SettingsModel>) {
        let fake = Fake::new();
        let window = fake.main_thread().window;
        let stored = stored.to_vec();
        let settings = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new(stored), cx);
            start(window, settings.clone(), cx);
            settings
        });
        (fake, settings)
    }

    fn set_show_in_dock(settings: &Entity<SettingsModel>, on: bool, cx: &mut TestAppContext) {
        cx.update(|cx| {
            settings.update(cx, |settings, cx| settings.set::<ShowInDock>(on, cx));
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_switch_on_at_start_makes_the_app_regular(cx: &mut TestAppContext) {
        let (fake, _) = started(&[("showInDock", json!(true))], cx);
        assert_eq!(fake.calls(), [REGULAR]);
        assert!(cx.update(|cx| shown(cx)));
    }

    #[gpui::test]
    fn the_switch_off_at_start_leaves_the_policy_to_the_startup_phase(cx: &mut TestAppContext) {
        let (fake, _) = started(&[], cx);
        assert!(
            fake.calls().is_empty(),
            "an Accessory call here would end the Regular phase of the start at once"
        );
        assert!(!cx.update(|cx| shown(cx)));
    }

    #[gpui::test]
    fn starting_with_the_switch_on_does_not_take_the_focus(cx: &mut TestAppContext) {
        let before = present::activations();
        let _ = started(&[("showInDock", json!(true))], cx);
        assert_eq!(present::activations(), before);
    }

    #[gpui::test]
    fn turning_the_switch_on_applies_at_once_and_activates_the_app(cx: &mut TestAppContext) {
        let (fake, settings) = started(&[], cx);
        let before = present::activations();

        set_show_in_dock(&settings, true, cx);

        assert_eq!(fake.calls(), [REGULAR]);
        assert!(cx.update(|cx| shown(cx)));
        assert_eq!(
            present::activations(),
            before + 1,
            "a Regular app needs an activation for its menu bar to appear"
        );
    }

    #[gpui::test]
    fn turning_the_switch_off_applies_at_once_without_activating(cx: &mut TestAppContext) {
        let (fake, settings) = started(&[("showInDock", json!(true))], cx);
        let before = present::activations();

        set_show_in_dock(&settings, false, cx);

        assert_eq!(fake.calls(), [REGULAR, ACCESSORY]);
        assert!(!cx.update(|cx| shown(cx)));
        assert_eq!(present::activations(), before);
    }

    #[gpui::test]
    fn another_setting_changing_makes_no_platform_call(cx: &mut TestAppContext) {
        let (fake, settings) = started(&[("showInDock", json!(true))], cx);
        let before = fake.calls().len();

        cx.update(|cx| {
            settings.update(cx, |settings, cx| {
                settings.set_raw("frecency.enabled", json!(false), cx);
            });
        });
        cx.run_until_parked();

        assert_eq!(fake.calls().len(), before);
    }

    #[gpui::test]
    fn switching_back_and_forth_follows_every_change(cx: &mut TestAppContext) {
        let (fake, settings) = started(&[], cx);
        for on in [true, false, true] {
            set_show_in_dock(&settings, on, cx);
        }
        assert_eq!(fake.calls(), [REGULAR, ACCESSORY, REGULAR]);
    }

    #[gpui::test]
    fn without_the_models_the_app_stays_as_it_is(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.main_thread().install();
        cx.update(init);
        assert!(fake.calls().is_empty());
        assert!(!cx.update(|cx| shown(cx)));
    }
}
