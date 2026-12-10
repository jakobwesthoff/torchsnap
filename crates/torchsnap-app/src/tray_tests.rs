// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{AppContext as _, TestAppContext};
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::keys::{DevConsoleEnabled, FrecencyEnabled};
use torchsnap_platform::fake::Fake;
use torchsnap_updates::state::{Available, FailedStep, Phase};

use super::*;
use crate::app_state::{AppState, Models};
use crate::bridge::call::BlockingPool;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::update::UpdatePort;
use crate::shell::registry::LauncherControl;
use crate::shell::spec::WindowId;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::update::FakeUpdate;

thread_local! {
    static OPENED: RefCell<Vec<OpenRequest>> = const { RefCell::new(Vec::new()) };
    static TOGGLES: Cell<usize> = const { Cell::new(0) };
}

fn opened() -> Vec<OpenRequest> {
    OPENED.with_borrow(Clone::clone)
}

/// Registers recording openers for every window the tray opens and a
/// launcher control that counts toggles.
fn register_recorders(cx: &mut App) {
    OPENED.with_borrow_mut(Vec::clear);
    TOGGLES.set(0);
    for id in [
        WindowId::Launcher,
        WindowId::Settings,
        WindowId::Console,
        WindowId::Update,
    ] {
        registry::register_opener(
            id,
            |request, _| {
                OPENED.with_borrow_mut(|opened| opened.push(request));
                Ok(())
            },
            cx,
        );
    }
    fn nothing(_: &mut App) {}
    registry::register_launcher_control(
        LauncherControl {
            show: nothing,
            hide: nothing,
            toggle: |_| TOGGLES.set(TOGGLES.get() + 1),
            dismiss: nothing,
            set_query: |_, _| {},
            status: |_| unreachable!("the tray never asks for the status"),
            snapshot: |_| unreachable!("the tray never asks for a snapshot"),
        },
        cx,
    );
}

fn installed(cx: &mut TestAppContext) -> Fake {
    installed_with(&[], cx).0
}

/// The tray installed over app models whose settings hold `stored`.
fn installed_with(
    stored: &[(&'static str, serde_json::Value)],
    cx: &mut TestAppContext,
) -> (Fake, Entity<SettingsModel>) {
    let fake = Fake::new();
    let tray = fake.main_thread().tray;
    let stored = stored.to_vec();
    let settings = cx.update(|cx| {
        register_recorders(cx);
        let settings = settings_model(FakeSettings::new(stored), cx);
        let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(torchsnap_platform::Platform::unsupported());
        state.models = Some(Models {
            settings: settings.clone(),
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        install(tray, cx);
        settings
    });
    (fake, settings)
}

fn set_dev_console(settings: &Entity<SettingsModel>, on: bool, cx: &mut TestAppContext) {
    cx.update(|cx| {
        settings.update(cx, |settings, cx| {
            settings.set::<DevConsoleEnabled>(on, cx);
        });
    });
    cx.run_until_parked();
}

fn choose(cx: &mut TestAppContext, id: &str) {
    cx.update(|cx| handle(TrayEvent::MenuItem { id: id.into() }, cx));
}

#[gpui::test]
fn the_menu_has_the_items_in_the_order_of_the_tauri_build(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let rows: Vec<_> = fake
        .state()
        .tray_menu
        .iter()
        .map(|row| match row {
            TrayMenuItem::Separator => "---".to_owned(),
            TrayMenuItem::Item {
                label, accelerator, ..
            } => match accelerator {
                Some(accelerator) => format!("{label} [{accelerator}]"),
                None => label.clone(),
            },
        })
        .collect();
    // The Quit key is the one the host's key table binds; `keymap_tests`
    // checks the macOS key's accelerator.
    let quit = match keymap::app_keys().key_of::<crate::actions::Quit>(host_os()) {
        Some(keys) => format!("Quit Torchsnap [{}]", keymap::accelerator(keys)),
        None => "Quit Torchsnap".to_owned(),
    };
    assert_eq!(
        rows,
        [
            "Open Launcher",
            "---",
            "Check for Updates...",
            "Settings...",
            "Developer Tools...",
            "---",
            quit.as_str(),
        ]
    );
}

#[gpui::test]
fn the_shown_tray_publishes_its_id_for_the_control_channel(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let tray = fake.main_thread().tray;
    let id = cx.update(tray_id);
    assert_eq!(id.get(), None);
    cx.update(|cx| install(tray.clone(), cx));
    assert_eq!(id.get(), tray.id());
    assert!(id.get().is_some());
}

#[gpui::test]
fn a_failing_show_publishes_no_id(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("Tray::show");
    let tray = fake.main_thread().tray;
    cx.update(|cx| install(tray, cx));
    assert_eq!(cx.update(tray_id).get(), None);
}

#[gpui::test]
fn developer_tools_start_hidden(cx: &mut TestAppContext) {
    let fake = installed(cx);
    assert!(fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
}

#[gpui::test]
fn developer_tools_show_at_start_while_the_setting_is_on(cx: &mut TestAppContext) {
    let (fake, _) = installed_with(&[("dev_console.enabled", serde_json::json!(true))], cx);
    assert!(!fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
}

#[gpui::test]
fn switching_the_setting_shows_and_hides_developer_tools(cx: &mut TestAppContext) {
    let (fake, settings) = installed_with(&[], cx);
    assert!(fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
    set_dev_console(&settings, true, cx);
    assert!(!fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
    set_dev_console(&settings, false, cx);
    assert!(fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
}

#[gpui::test]
fn another_setting_changing_makes_no_platform_call(cx: &mut TestAppContext) {
    let (fake, settings) = installed_with(&[], cx);
    let before = fake.calls().len();
    cx.update(|cx| {
        settings.update(cx, |settings, cx| {
            settings.set::<FrecencyEnabled>(false, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(fake.calls().len(), before);
}

#[gpui::test]
fn an_offer_keeps_developer_tools_shown_by_the_setting(cx: &mut TestAppContext) {
    let (fake, _) = installed_with(&[("dev_console.enabled", serde_json::json!(true))], cx);
    let update = update_model(Phase::Idle, cx);
    cx.update(observe_update);
    update.announce_phase(offer("0.17.0"));
    cx.run_until_parked();
    assert!(!fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
    assert_eq!(
        labels_set(&fake),
        ["Tray::set_label check-updates=Update to 0.17.0..."]
    );
}

#[gpui::test]
fn a_failing_show_installs_nothing(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("Tray::show");
    let tray = fake.main_thread().tray;
    cx.update(|cx| install(tray, cx));
    assert_eq!(fake.calls(), ["Tray::show 7"]);
    // With no tray, a sync has nothing to touch and must not panic.
    let on = TrayView {
        developer_tools: true,
        ..TrayView::default()
    };
    cx.update(|cx| sync(on, cx));
    assert_eq!(fake.calls(), ["Tray::show 7"]);
}

#[gpui::test]
fn each_item_opens_what_the_architecture_table_says(cx: &mut TestAppContext) {
    installed(cx);
    for id in [OPEN_LAUNCHER, SETTINGS, DEVELOPER_TOOLS] {
        choose(cx, id);
    }
    assert_eq!(
        opened(),
        [
            OpenRequest::Launcher,
            OpenRequest::Settings { section: None },
            OpenRequest::Console,
        ]
    );
}

/// The update model over a fake port, as `update::init` makes it.
fn update_model(phase: Phase, cx: &mut TestAppContext) -> Arc<FakeUpdate> {
    let fake = FakeUpdate::new(phase);
    let port: Arc<dyn UpdatePort> = fake.clone();
    cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        crate::update::init_with(port, settings, BlockingPool::TEST_EXECUTOR, |_| {}, cx);
    });
    fake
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

fn labels_set(fake: &Fake) -> Vec<String> {
    fake.calls()
        .into_iter()
        .filter(|call| call.starts_with("Tray::set_label check-updates="))
        .collect()
}

#[gpui::test]
fn check_for_updates_starts_a_manual_check_and_opens_no_window_itself(cx: &mut TestAppContext) {
    installed(cx);
    let update = update_model(Phase::Idle, cx);
    choose(cx, CHECK_UPDATES);
    cx.run_until_parked();
    assert_eq!(update.calls(), ["check Manual"]);
    assert!(opened().is_empty(), "the model asks for the window");
}

#[gpui::test]
fn check_for_updates_without_a_model_does_nothing(cx: &mut TestAppContext) {
    installed(cx);
    choose(cx, CHECK_UPDATES);
    assert!(opened().is_empty());
}

#[gpui::test]
fn an_offer_relabels_the_item_and_the_end_of_it_restores_the_label(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let update = update_model(Phase::Idle, cx);
    cx.update(observe_update);
    assert!(labels_set(&fake).is_empty(), "nothing to change yet");

    update.announce_phase(offer("0.17.0"));
    cx.run_until_parked();
    assert_eq!(
        labels_set(&fake),
        ["Tray::set_label check-updates=Update to 0.17.0..."]
    );

    update.announce_phase(Phase::Idle);
    cx.run_until_parked();
    assert_eq!(
        labels_set(&fake).last().map(String::as_str),
        Some("Tray::set_label check-updates=Check for Updates...")
    );
}

#[gpui::test]
fn an_offer_that_waits_at_start_labels_the_item_at_once(cx: &mut TestAppContext) {
    let fake = installed(cx);
    update_model(offer("0.17.0"), cx);
    cx.update(observe_update);
    assert_eq!(
        labels_set(&fake),
        ["Tray::set_label check-updates=Update to 0.17.0..."]
    );
}

#[gpui::test]
fn the_relabel_keeps_the_developer_tools_flag(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let update = update_model(Phase::Idle, cx);
    cx.update(observe_update);
    let on = TrayView {
        developer_tools: true,
        ..TrayView::default()
    };
    cx.update(|cx| sync(on, cx));
    update.announce_phase(offer("0.17.0"));
    cx.run_until_parked();
    assert!(!fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
}

#[gpui::test]
fn progress_phases_leave_the_label_alone(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let update = update_model(Phase::Idle, cx);
    cx.update(observe_update);
    for phase in [
        Phase::Checking,
        Phase::Failed {
            step: FailedStep::Check,
            error: SharedError::from(anyhow::anyhow!("x")),
        },
    ] {
        update.announce_phase(phase);
        cx.run_until_parked();
    }
    assert!(labels_set(&fake).is_empty());
}

#[gpui::test]
fn a_left_click_toggles_the_launcher_and_opens_nothing(cx: &mut TestAppContext) {
    installed(cx);
    cx.update(|cx| handle(TrayEvent::LeftClick, cx));
    cx.update(|cx| handle(TrayEvent::LeftClick, cx));
    assert_eq!(TOGGLES.get(), 2);
    assert!(opened().is_empty());
}

#[gpui::test]
fn an_unknown_item_does_nothing(cx: &mut TestAppContext) {
    installed(cx);
    choose(cx, "no-such-item");
    assert!(opened().is_empty());
}

#[gpui::test]
fn an_item_whose_window_is_not_registered_is_survived(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let tray = fake.main_thread().tray;
    cx.update(|cx| install(tray, cx));
    choose(cx, SETTINGS);
}

#[gpui::test]
fn quit_runs_the_shutdown_once_and_opens_nothing(cx: &mut TestAppContext) {
    installed(cx);
    let ran = Rc::new(Cell::new(0));
    let counter = ran.clone();
    cx.update(|cx| {
        let mut state = AppState::new(torchsnap_platform::Platform::unsupported());
        state.on_quit = Some(Box::new(move || counter.set(counter.get() + 1)));
        cx.set_global(state);
    });
    choose(cx, QUIT);
    assert_eq!(ran.get(), 1);
    assert!(opened().is_empty());
}

#[gpui::test]
fn a_waiting_update_relabels_the_check_item_and_back(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let waiting = TrayView {
        waiting_update: Some("0.17.0".into()),
        ..TrayView::default()
    };
    cx.update(|cx| sync(waiting, cx));
    assert!(
        fake.calls()
            .contains(&"Tray::set_label check-updates=Update to 0.17.0...".to_owned())
    );
    cx.update(|cx| sync(TrayView::default(), cx));
    assert_eq!(
        fake.calls().last().map(String::as_str),
        Some("Tray::set_label check-updates=Check for Updates...")
    );
}

#[gpui::test]
fn the_console_flag_shows_and_hides_developer_tools(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let on = TrayView {
        developer_tools: true,
        ..TrayView::default()
    };
    cx.update(|cx| sync(on, cx));
    assert!(!fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
    cx.update(|cx| sync(TrayView::default(), cx));
    assert!(fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
}

#[gpui::test]
fn syncing_an_unchanged_view_makes_no_platform_call(cx: &mut TestAppContext) {
    let fake = installed(cx);
    let before = fake.calls().len();
    cx.update(|cx| sync(TrayView::default(), cx));
    assert_eq!(fake.calls().len(), before);
    let waiting = TrayView {
        waiting_update: Some("1.0.0".into()),
        ..TrayView::default()
    };
    cx.update(|cx| sync(waiting.clone(), cx));
    let after_change = fake.calls().len();
    cx.update(|cx| sync(waiting, cx));
    assert_eq!(fake.calls().len(), after_change);
}

#[test]
fn every_menu_item_maps_to_its_own_action() {
    let ids: Vec<_> = menu()
        .into_iter()
        .filter_map(|row| match row {
            TrayMenuItem::Item { id, .. } => Some(id),
            TrayMenuItem::Separator => None,
        })
        .collect();
    let mut actions: Vec<_> = ids
        .iter()
        .map(|id| format!("{:?}", action_for(id).expect("every item has an action")))
        .collect();
    actions.sort();
    actions.dedup();
    assert_eq!(actions.len(), ids.len());
}

#[test]
fn the_embedded_icon_is_a_png() {
    assert_eq!(&ICON_PNG[1..4], b"PNG");
}

// ---- the tray while the app quits ---------------------------

#[gpui::test]
fn a_deactivated_tray_has_no_item_left_to_choose(cx: &mut TestAppContext) {
    let fake = installed(cx);

    cx.update(deactivate);

    let hidden = fake.state().hidden_tray_items.clone();
    for id in ALL_ITEMS {
        assert!(hidden.contains(id), "{id} is still in the menu");
    }
    assert!(
        fake.state().tray_id.is_some(),
        "the icon stays until the process ends"
    );
}

#[gpui::test]
fn a_deactivated_tray_ignores_a_click_and_a_menu_choice(cx: &mut TestAppContext) {
    let _fake = installed(cx);
    cx.update(deactivate);

    cx.update(|cx| handle(TrayEvent::LeftClick, cx));
    for id in ALL_ITEMS {
        choose(cx, id);
    }

    assert_eq!(TOGGLES.get(), 0);
    assert!(opened().is_empty(), "{:?}", opened());
}

#[gpui::test]
fn a_deactivated_tray_follows_no_later_change_of_the_app(cx: &mut TestAppContext) {
    let (fake, settings) = installed_with(&[], cx);
    cx.update(deactivate);
    let before = fake.calls().len();

    set_dev_console(&settings, true, cx);

    assert_eq!(fake.calls().len(), before, "no call reached the platform");
    assert!(fake.state().hidden_tray_items.contains(DEVELOPER_TOOLS));
}

#[gpui::test]
fn deactivating_without_a_shown_tray_does_nothing(cx: &mut TestAppContext) {
    cx.update(deactivate);
}
