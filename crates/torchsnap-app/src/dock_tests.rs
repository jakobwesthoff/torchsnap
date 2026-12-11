// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{AppContext as _, OwnedMenuItem, TestAppContext};
use serde_json::json;
use torchsnap_platform::fake::Fake;
use torchsnap_platform::{PlatformResult, RawWindowHandle, Rect, Screen};
use torchsnap_updates::state::{Available, Phase};

use super::*;
use crate::app_state::{AppState, Models};
use crate::bridge::call::BlockingPool;
use crate::models::launcher_session::LauncherSession;
use crate::ports::update::UpdatePort;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::surface::Recorder;
use crate::test_support::update::FakeUpdate;

const REGULAR: &str = "NativeWindow::set_regular_activation true";
const ACCESSORY: &str = "NativeWindow::set_regular_activation false";

/// The Dock menus the follower set, as the labels and action names the
/// system would show.
type DockMenus = Rc<RefCell<Vec<Vec<MenuItem>>>>;

/// The Dock follower started over a settings model that holds `stored`,
/// with the record of what it asked of the app.
fn started_recording(
    stored: &[(&'static str, serde_json::Value)],
    cx: &mut TestAppContext,
) -> (Fake, Entity<SettingsModel>, Recorder) {
    let fake = Fake::new();
    let window = fake.main_thread().window;
    let stored = stored.to_vec();
    let (settings, recorder) = cx.update(|cx| {
        let recorder = Recorder::install(cx);
        let settings = settings_model(FakeSettings::new(stored), cx);
        start(window, settings.clone(), cx);
        (settings, recorder)
    });
    (fake, settings, recorder)
}

/// [`started_recording`] with the Dock menus the follower set.
fn started(
    stored: &[(&'static str, serde_json::Value)],
    cx: &mut TestAppContext,
) -> (Fake, Entity<SettingsModel>, DockMenus) {
    let (fake, settings, recorder) = started_recording(stored, cx);
    (fake, settings, recorder.dock_menus())
}

fn set_show_in_dock(settings: &Entity<SettingsModel>, on: bool, cx: &mut TestAppContext) {
    cx.update(|cx| {
        settings.update(cx, |settings, cx| settings.set::<ShowInDock>(on, cx));
    });
    cx.run_until_parked();
}

/// A change of the setting that comes from the store, as a reload of
/// `settings.json` brings it, not from the General page.
fn reload_show_in_dock(settings: &Entity<SettingsModel>, on: bool, cx: &mut TestAppContext) {
    set_show_in_dock(settings, on, cx);
}

/// The General page's switch.
fn choose_in_dock(settings: &Entity<SettingsModel>, on: bool, cx: &mut TestAppContext) {
    cx.update(|cx| choose_show_in_dock(settings, on, cx));
    cx.run_until_parked();
}

fn set_console(settings: &Entity<SettingsModel>, on: bool, cx: &mut TestAppContext) {
    cx.update(|cx| {
        settings.update(cx, |settings, cx| settings.set::<DevConsoleEnabled>(on, cx));
    });
    cx.run_until_parked();
}

/// The menu bar the platform holds, as one line per menu: its name and
/// then its rows, `Label [action]`, `---` or the Services submenu.
fn bar(cx: &mut TestAppContext) -> Vec<String> {
    let menus = cx
        .update(|cx| cx.get_menus())
        .expect("the test platform keeps the menus");
    menus
        .into_iter()
        .map(|menu| {
            let rows: Vec<String> = menu
                .items
                .iter()
                .map(|item| match item {
                    OwnedMenuItem::Separator => "---".to_owned(),
                    OwnedMenuItem::Action { name, action, .. } => {
                        format!("{name} [{}]", action.name())
                    }
                    OwnedMenuItem::SystemMenu(system) => system.name.to_string(),
                    OwnedMenuItem::Submenu(submenu) => format!("{} >", submenu.name),
                })
                .collect();
            format!("{}: {}", menu.name, rows.join(" | "))
        })
        .collect()
}

fn menu_names(cx: &mut TestAppContext) -> Vec<String> {
    bar(cx)
        .into_iter()
        .map(|line| line.split(':').next().unwrap_or_default().to_owned())
        .collect()
}

/// One Dock menu as `Label [action]` rows.
fn dock_rows(items: &[MenuItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            MenuItem::Action { name, action, .. } => {
                format!("{name} [{}]", action.name())
            }
            MenuItem::Separator => "---".to_owned(),
            _ => "other".to_owned(),
        })
        .collect()
}

/// A window that logs the calls the app makes on it in the order they
/// happen, next to the `dock.rs` events (`set_menus`, `activate`).
struct Ordered {
    inner: Rc<dyn NativeWindow>,
    events: Rc<RefCell<Vec<String>>>,
}

impl NativeWindow for Ordered {
    fn prepare_panel(&self, w: RawWindowHandle) -> PlatformResult<()> {
        self.inner.prepare_panel(w)
    }
    fn set_frame(&self, w: RawWindowHandle, frame: Rect) -> PlatformResult<()> {
        self.inner.set_frame(w, frame)
    }
    fn show_without_activation(&self, w: RawWindowHandle) -> PlatformResult<()> {
        self.inner.show_without_activation(w)
    }
    fn set_collection_behavior(&self, w: RawWindowHandle) -> PlatformResult<()> {
        self.inner.set_collection_behavior(w)
    }
    fn set_close_enabled(&self, w: RawWindowHandle, enabled: bool) -> PlatformResult<()> {
        self.inner.set_close_enabled(w, enabled)
    }
    fn screens(&self) -> Vec<Screen> {
        self.inner.screens()
    }
    fn cursor(&self) -> (f64, f64) {
        self.inner.cursor()
    }
    fn main_screen_scale(&self) -> f64 {
        self.inner.main_screen_scale()
    }
    fn deactivate_app(&self) {
        self.events.borrow_mut().push("deactivate".to_owned());
        self.inner.deactivate_app();
    }
    fn app_is_active(&self) -> bool {
        self.inner.app_is_active()
    }
    fn set_regular_activation(&self, regular: bool) {
        self.events.borrow_mut().push(format!("regular {regular}"));
        self.inner.set_regular_activation(regular);
    }
}

/// The follower started over an [`Ordered`] window, with the app active
/// or not. Returns the events as they will be logged.
fn started_ordered(
    stored: &[(&'static str, serde_json::Value)],
    app_active: bool,
    cx: &mut TestAppContext,
) -> (Entity<SettingsModel>, Rc<RefCell<Vec<String>>>) {
    let fake = Fake::new();
    fake.state().app_active = app_active;
    let events = Rc::new(RefCell::new(Vec::new()));
    let window = Rc::new(Ordered {
        inner: fake.main_thread().window,
        events: events.clone(),
    });
    let stored = stored.to_vec();
    let log = events.clone();
    let settings = cx.update(|cx| {
        Recorder::install_sharing(log, cx);
        let settings = settings_model(FakeSettings::new(stored), cx);
        start(window, settings.clone(), cx);
        settings
    });
    (settings, events)
}

fn logged(events: &Rc<RefCell<Vec<String>>>) -> Vec<String> {
    events.borrow().clone()
}

fn offer(version: &str) -> Phase {
    Phase::Available(Available {
        installed: "0.16.0".into(),
        version: version.into(),
        releases: vec![],
        pending_gadget_changes: 0,
        location_problem: None,
        download_url: "https://example.invalid/Torchsnap.dmg".into(),
    })
}

/// The update model in `phase`, as `update::init` makes it.
fn update_model(phase: Phase, cx: &mut TestAppContext) -> Arc<FakeUpdate> {
    let fake = FakeUpdate::new(phase);
    let port: Arc<dyn UpdatePort> = fake.clone();
    cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        crate::update::init_with(port, settings, BlockingPool::TEST_EXECUTOR, |_| {}, cx);
    });
    fake
}

// =====================================================
// The activation policy
// =====================================================

#[gpui::test]
fn the_switch_on_at_start_makes_the_app_regular(cx: &mut TestAppContext) {
    let (fake, _, _) = started(&[("show_in_dock", json!(true))], cx);
    assert_eq!(fake.calls(), [REGULAR]);
    assert!(cx.update(|cx| shown(cx)));
}

#[gpui::test]
fn the_switch_off_at_start_leaves_the_policy_to_the_startup_phase(cx: &mut TestAppContext) {
    let (fake, _, _) = started(&[], cx);
    assert!(
        fake.calls().is_empty(),
        "an Accessory call here would end the Regular phase of the start at once"
    );
    assert!(!cx.update(|cx| shown(cx)));
}

#[gpui::test]
fn starting_with_the_switch_on_does_not_take_the_focus(cx: &mut TestAppContext) {
    let (_, _, recorder) = started_recording(&[("show_in_dock", json!(true))], cx);
    assert_eq!(recorder.activations(), 0);
}

#[gpui::test]
fn turning_the_switch_on_applies_at_once_and_activates_the_app(cx: &mut TestAppContext) {
    let (fake, settings, recorder) = started_recording(&[], cx);
    let before = recorder.activations();

    choose_in_dock(&settings, true, cx);
    cx.executor().advance_clock(REACTIVATE_DELAY);

    assert_eq!(fake.calls(), [REGULAR]);
    assert!(cx.update(|cx| shown(cx)));
    assert_eq!(
        recorder.activations(),
        before + 1,
        "a Regular app needs an activation for its menu bar to appear"
    );
}

#[gpui::test]
fn an_active_app_that_becomes_regular_is_bounced_after_its_menu_bar_is_set(
    cx: &mut TestAppContext,
) {
    let (settings, events) = started_ordered(&[], true, cx);

    choose_in_dock(&settings, true, cx);
    assert_eq!(
        logged(&events),
        ["regular true", "set_menus", "deactivate"],
        "the activation waits for a later turn of the run loop"
    );

    cx.executor().advance_clock(REACTIVATE_DELAY);
    assert_eq!(
        logged(&events),
        ["regular true", "set_menus", "deactivate", "activate"]
    );
}

#[gpui::test]
fn an_inactive_app_is_activated_without_a_deactivation(cx: &mut TestAppContext) {
    let (settings, events) = started_ordered(&[], false, cx);

    choose_in_dock(&settings, true, cx);
    cx.executor().advance_clock(REACTIVATE_DELAY);

    assert_eq!(logged(&events), ["regular true", "set_menus", "activate"]);
}

#[gpui::test]
fn a_reloaded_switch_sets_the_menu_bar_and_nothing_more(cx: &mut TestAppContext) {
    let (settings, events) = started_ordered(&[], true, cx);

    reload_show_in_dock(&settings, true, cx);
    cx.executor().advance_clock(REACTIVATE_DELAY);

    assert_eq!(logged(&events), ["regular true", "set_menus"]);
}

#[gpui::test]
fn a_start_with_the_switch_on_bounces_an_active_app(cx: &mut TestAppContext) {
    let (_, events) = started_ordered(&[("show_in_dock", json!(true))], true, cx);
    assert_eq!(logged(&events), ["regular true", "set_menus", "deactivate"]);

    cx.executor().advance_clock(REACTIVATE_DELAY);
    assert_eq!(
        logged(&events),
        ["regular true", "set_menus", "deactivate", "activate"]
    );
}

#[gpui::test]
fn a_start_with_the_switch_on_leaves_an_inactive_app_alone(cx: &mut TestAppContext) {
    let (_, events) = started_ordered(&[("show_in_dock", json!(true))], false, cx);
    cx.executor().advance_clock(REACTIVATE_DELAY);
    assert_eq!(logged(&events), ["regular true", "set_menus"]);
}

#[gpui::test]
fn turning_the_switch_off_drops_the_menu_bar_after_the_policy(cx: &mut TestAppContext) {
    let (settings, events) = started_ordered(&[("show_in_dock", json!(true))], false, cx);
    events.borrow_mut().clear();

    choose_in_dock(&settings, false, cx);

    assert_eq!(logged(&events), ["regular false", "set_menus"]);
    assert!(bar(cx).is_empty());
}

#[gpui::test]
fn a_reloaded_switch_changes_the_policy_without_activating(cx: &mut TestAppContext) {
    let (fake, settings, recorder) = started_recording(&[], cx);
    let before = recorder.activations();

    reload_show_in_dock(&settings, true, cx);

    assert_eq!(fake.calls(), [REGULAR]);
    assert_eq!(
        recorder.activations(),
        before,
        "an edit of settings.json from outside must not take the focus"
    );
}

#[gpui::test]
fn a_reload_after_a_choice_does_not_activate(cx: &mut TestAppContext) {
    let (_, settings, recorder) = started_recording(&[], cx);
    choose_in_dock(&settings, true, cx);
    choose_in_dock(&settings, false, cx);
    let before = recorder.activations();

    reload_show_in_dock(&settings, true, cx);

    assert_eq!(recorder.activations(), before);
}

#[gpui::test]
fn turning_the_switch_off_applies_at_once_without_activating(cx: &mut TestAppContext) {
    let (fake, settings, recorder) = started_recording(&[("show_in_dock", json!(true))], cx);
    let before = recorder.activations();

    set_show_in_dock(&settings, false, cx);

    assert_eq!(fake.calls(), [REGULAR, ACCESSORY]);
    assert!(!cx.update(|cx| shown(cx)));
    assert_eq!(recorder.activations(), before);
}

#[gpui::test]
fn another_setting_changing_makes_no_platform_call(cx: &mut TestAppContext) {
    let (fake, settings, _) = started(&[("show_in_dock", json!(true))], cx);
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
    let (fake, settings, _) = started(&[], cx);
    for on in [true, false, true] {
        set_show_in_dock(&settings, on, cx);
    }
    assert_eq!(fake.calls(), [REGULAR, ACCESSORY, REGULAR]);
}

/// Runs `init` over an app state on `fake`'s services whose settings
/// ask for the Dock.
fn init_with_the_dock_switched_on(fake: &Fake, cx: &mut TestAppContext) {
    fake.main_thread().install();
    cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([("show_in_dock", json!(true))]), cx);
        let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(fake.platform());
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        init(cx);
    });
}

#[gpui::test]
fn init_follows_the_settings_model_of_the_app_state(cx: &mut TestAppContext) {
    let fake = Fake::new();
    init_with_the_dock_switched_on(&fake, cx);
    assert_eq!(fake.calls(), [REGULAR]);
    assert!(cx.update(|cx| shown(cx)));
}

#[gpui::test]
fn init_leaves_a_platform_without_a_dock_alone(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state().features.dock = false;
    init_with_the_dock_switched_on(&fake, cx);
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    assert!(!cx.update(|cx| shown(cx)));
}

#[gpui::test]
fn the_hide_actions_leave_the_platform_alone_while_the_app_is_accessory(cx: &mut TestAppContext) {
    let _ = started(&[], cx);
    // GPUI's test platform panics when it is asked to hide or unhide
    // the app, so reaching the end is the assertion.
    cx.update(|cx| {
        actions::init(cx);
        cx.dispatch_action(&actions::HideApp);
        cx.dispatch_action(&actions::HideOthers);
        cx.dispatch_action(&actions::ShowAll);
    });
}

#[gpui::test]
fn without_the_models_the_app_stays_as_it_is(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.main_thread().install();
    cx.update(init);
    assert!(fake.calls().is_empty());
    assert!(!cx.update(|cx| shown(cx)));
}

#[gpui::test]
fn the_hide_actions_act_only_while_the_app_shows_in_the_dock(cx: &mut TestAppContext) {
    let (_, settings, _) = started(&[], cx);
    assert!(!cx.update(|cx| menu_actions_enabled(cx)));
    set_show_in_dock(&settings, true, cx);
    assert!(cx.update(|cx| menu_actions_enabled(cx)));
    set_show_in_dock(&settings, false, cx);
    assert!(!cx.update(|cx| menu_actions_enabled(cx)));
}

// =====================================================
// The menu bar
// =====================================================

#[gpui::test]
fn an_accessory_app_has_no_menu_bar(cx: &mut TestAppContext) {
    let _ = started(&[], cx);
    assert!(bar(cx).is_empty());
}

#[gpui::test]
fn the_menu_bar_comes_with_the_switch_and_goes_with_it(cx: &mut TestAppContext) {
    let (_, settings, _) = started(&[], cx);

    set_show_in_dock(&settings, true, cx);
    assert_eq!(menu_names(cx), ["Torchsnap", "Launcher", "Edit", "Window"]);

    set_show_in_dock(&settings, false, cx);
    assert!(bar(cx).is_empty());
}

#[gpui::test]
fn a_regular_start_has_the_menu_bar_at_once(cx: &mut TestAppContext) {
    let _ = started(&[("show_in_dock", json!(true))], cx);
    assert_eq!(menu_names(cx), ["Torchsnap", "Launcher", "Edit", "Window"]);
}

#[gpui::test]
fn the_application_menu_has_the_usual_items_in_order(cx: &mut TestAppContext) {
    let _ = started(&[("show_in_dock", json!(true))], cx);
    assert_eq!(
        bar(cx)[0],
        "Torchsnap: About Torchsnap [app::ShowAbout] | --- | \
             Settings... [app::OpenSettings] | \
             Check for Updates... [app::CheckForUpdates] | --- | Services | --- | \
             Hide Torchsnap [app::HideApp] | Hide Others [app::HideOthers] | \
             Show All [app::ShowAll] | --- | Quit Torchsnap [app::Quit]"
    );
}

#[gpui::test]
fn the_other_menus_offer_the_launcher_editing_and_windows(cx: &mut TestAppContext) {
    let _ = started(&[("show_in_dock", json!(true))], cx);
    let bar = bar(cx);
    assert_eq!(bar[1], "Launcher: Open Launcher [app::OpenLauncher]");
    assert_eq!(
        bar[2],
        "Edit: Undo [text::Undo] | Redo [text::Redo] | --- | Cut [text::Cut] | \
             Copy [text::Copy] | Paste [text::Paste] | Select All [text::SelectAll]"
    );
    assert_eq!(
        bar[3],
        "Window: Minimize [app::Minimize] | Close Window [app::CloseWindow]"
    );
}

#[gpui::test]
fn developer_tools_are_in_the_launcher_menu_only_while_the_console_is_on(cx: &mut TestAppContext) {
    let (_, settings, _) = started(&[("show_in_dock", json!(true))], cx);

    set_console(&settings, true, cx);
    assert_eq!(
        bar(cx)[1],
        "Launcher: Open Launcher [app::OpenLauncher] | \
             Developer Tools... [app::OpenConsole]"
    );

    set_console(&settings, false, cx);
    assert_eq!(bar(cx)[1], "Launcher: Open Launcher [app::OpenLauncher]");
}

#[gpui::test]
fn the_first_menu_bar_shows_a_waiting_update(cx: &mut TestAppContext) {
    let _update = update_model(offer("0.17.0"), cx);
    let _ = started(&[("show_in_dock", json!(true))], cx);
    assert!(
        bar(cx)[0].contains("Update to 0.17.0... [app::CheckForUpdates]"),
        "{}",
        bar(cx)[0]
    );
}

#[gpui::test]
fn a_waiting_update_relabels_and_its_end_restores_the_menu_item(cx: &mut TestAppContext) {
    let update = update_model(Phase::Idle, cx);
    let (_, _, dock) = started(&[("show_in_dock", json!(true))], cx);
    let dock_sets = dock.borrow().len();

    update.announce_phase(offer("0.17.0"));
    cx.run_until_parked();
    assert!(bar(cx)[0].contains("Update to 0.17.0..."));

    update.announce_phase(Phase::Idle);
    cx.run_until_parked();
    assert!(bar(cx)[0].contains("Check for Updates..."));
    assert_eq!(
        dock.borrow().len(),
        dock_sets,
        "the Dock menu has no update item and is not set again"
    );
}

#[gpui::test]
fn a_setting_that_changes_no_menu_sets_none(cx: &mut TestAppContext) {
    let (_, settings, dock) = started(&[("show_in_dock", json!(true))], cx);
    let bar_before = bar(cx);
    let dock_sets = dock.borrow().len();

    cx.update(|cx| {
        settings.update(cx, |settings, cx| {
            settings.set_raw("frecency.enabled", json!(false), cx);
        });
    });
    cx.run_until_parked();

    assert_eq!(bar(cx), bar_before);
    assert_eq!(dock.borrow().len(), dock_sets);
}

// =====================================================
// The Dock menu
// =====================================================

#[gpui::test]
fn the_dock_menu_offers_the_launcher_and_settings(cx: &mut TestAppContext) {
    let (_, _, dock) = started(&[], cx);
    let dock = dock.borrow();
    assert_eq!(dock.len(), 1, "set once at start");
    assert_eq!(
        dock_rows(&dock[0]),
        [
            "Open Launcher [app::OpenLauncher]",
            "Settings [app::OpenSettings]"
        ]
    );
}

#[gpui::test]
fn the_dock_menu_adds_developer_tools_while_the_console_is_on(cx: &mut TestAppContext) {
    let (_, settings, dock) = started(&[("dev_console.enabled", json!(true))], cx);
    assert_eq!(
        dock_rows(&dock.borrow()[0]),
        [
            "Open Launcher [app::OpenLauncher]",
            "Settings [app::OpenSettings]",
            "Developer Tools [app::OpenConsole]"
        ]
    );
    set_console(&settings, false, cx);
    assert_eq!(
        dock_rows(&dock.borrow()[1]),
        [
            "Open Launcher [app::OpenLauncher]",
            "Settings [app::OpenSettings]"
        ]
    );
}

#[gpui::test]
fn the_console_switch_rebuilds_the_dock_menu(cx: &mut TestAppContext) {
    let (_, settings, dock) = started(&[], cx);
    assert_eq!(dock.borrow().len(), 1);

    set_console(&settings, true, cx);
    assert_eq!(dock.borrow().len(), 2);
    assert_eq!(
        dock_rows(&dock.borrow()[1]),
        [
            "Open Launcher [app::OpenLauncher]",
            "Settings [app::OpenSettings]",
            "Developer Tools [app::OpenConsole]"
        ]
    );

    set_console(&settings, false, cx);
    assert_eq!(dock.borrow().len(), 3);
    assert_eq!(
        dock_rows(&dock.borrow()[2]),
        [
            "Open Launcher [app::OpenLauncher]",
            "Settings [app::OpenSettings]"
        ]
    );
}

#[gpui::test]
fn the_menus_follow_the_console_without_a_tray(cx: &mut TestAppContext) {
    // No tray was shown or installed in this app: the follower reads
    // the models itself.
    let (_, settings, dock) = started(&[("show_in_dock", json!(true))], cx);
    set_console(&settings, true, cx);
    assert_eq!(dock.borrow().len(), 2);
    assert!(bar(cx)[1].contains("Developer Tools..."));
}

#[gpui::test]
fn turning_the_switch_changes_no_dock_menu(cx: &mut TestAppContext) {
    let (_, settings, dock) = started(&[], cx);
    set_show_in_dock(&settings, true, cx);
    set_show_in_dock(&settings, false, cx);
    assert_eq!(dock.borrow().len(), 1);
}

// =====================================================
// Every command has its action
// =====================================================

#[gpui::test]
fn every_command_of_the_menus_has_a_handler_or_a_text_field(cx: &mut TestAppContext) {
    cx.update(|cx| {
        actions::init(cx);
        for section in menu_bar(&TrayView {
            waiting_update: None,
            developer_tools: true,
        }) {
            for entry in section.entries {
                let Entry::Command { command, .. } = entry else {
                    continue;
                };
                if command.os_action().is_some() {
                    // The focused text field handles these.
                    continue;
                }
                assert!(cx.is_action_available(&*command.action()), "{:?}", command);
            }
        }
    });
}
