// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tray menu's content over the platform's `Tray`.
//!
//! This module owns what the menu says and does. Nothing else calls the
//! platform tray's setters, so the menu cannot drift from the state it
//! reflects.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{App, Global};
use torchsnap_platform::{MainThreadPlatform, Tray, TrayEvent, TrayMenuItem};

use crate::app_state;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

/// The template icon, tinted by the menu bar. It stays in the Tauri
/// build's icon directory until the removal package moves it.
const ICON_PNG: &[u8] = include_bytes!("../../../src-tauri/icons/tray-icon-template.png");

/// The label "Check for Updates..." has while no update waits.
const CHECK_LABEL: &str = "Check for Updates...";

/// Cmd+Q, as the Tauri build's menu declared it.
///
/// TODO: take it from the keymap table once F7 provides one, so the menu
/// and the keymap cannot disagree.
const QUIT_ACCELERATOR: &str = "CmdOrCtrl+Q";

const OPEN_LAUNCHER: &str = "open-launcher";
const CHECK_UPDATES: &str = "check-updates";
const SETTINGS: &str = "settings";
const DEVELOPER_TOOLS: &str = "developer-tools";
const QUIT: &str = "quit";

/// What choosing a menu item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenLauncher,
    CheckForUpdates,
    OpenSettings,
    OpenConsole,
    Quit,
}

/// The two facts of the app that change what the menu shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayView {
    /// The version of an update that waits after "Later". Relabels
    /// "Check for Updates...".
    pub waiting_update: Option<String>,
    /// `devConsole.enabled`. "Developer Tools..." shows only while on.
    pub developer_tools: bool,
}

impl TrayView {
    fn check_label(&self) -> String {
        match &self.waiting_update {
            Some(version) => format!("Update to {version}..."),
            None => CHECK_LABEL.to_owned(),
        }
    }
}

/// The menu in display order, every item present. Hiding "Developer
/// Tools..." is a visibility call, not a different menu.
pub fn menu() -> Vec<TrayMenuItem> {
    let item = |id: &str, label: &str, accelerator: Option<&str>| TrayMenuItem::Item {
        id: id.to_owned(),
        label: label.to_owned(),
        accelerator: accelerator.map(str::to_owned),
    };
    vec![
        item(OPEN_LAUNCHER, "Open Launcher", None),
        TrayMenuItem::Separator,
        item(CHECK_UPDATES, CHECK_LABEL, None),
        item(SETTINGS, "Settings...", None),
        item(DEVELOPER_TOOLS, "Developer Tools...", None),
        TrayMenuItem::Separator,
        item(QUIT, "Quit Torchsnap", Some(QUIT_ACCELERATOR)),
    ]
}

pub fn action_for(id: &str) -> Option<TrayAction> {
    Some(match id {
        OPEN_LAUNCHER => TrayAction::OpenLauncher,
        CHECK_UPDATES => TrayAction::CheckForUpdates,
        SETTINGS => TrayAction::OpenSettings,
        DEVELOPER_TOOLS => TrayAction::OpenConsole,
        QUIT => TrayAction::Quit,
        _ => return None,
    })
}

/// The id of the shown status item, readable from any thread because the
/// control channel's `info` asks for it from a core thread. Empty until
/// the tray is shown.
#[derive(Clone, Default)]
pub struct TrayId(Arc<Mutex<Option<String>>>);

impl Global for TrayId {}

impl TrayId {
    pub fn get(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set(&self, id: Option<String>) {
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = id;
    }
}

/// The shared handle. Core starts before the tray is shown, so both ask
/// for the same default global and meet in it.
pub fn tray_id(cx: &mut App) -> TrayId {
    cx.default_global::<TrayId>().clone()
}

/// The shown tray and the view it was last synced to.
struct Shown {
    tray: Rc<dyn Tray>,
    view: TrayView,
}

impl Global for Shown {}

impl Shown {
    fn set_developer_tools(&self, visible: bool) {
        if let Err(error) = self.tray.set_visible(DEVELOPER_TOOLS, visible) {
            log::warn!("{error}");
        }
    }
}

/// Shows the tray on the main thread's platform, with the menu for the
/// default view.
pub fn init(cx: &mut App) {
    match MainThreadPlatform::current() {
        Some(platform) => install(platform.tray, cx),
        None => log::error!("the tray cannot start: no main-thread platform"),
    }
}

fn install(tray: Rc<dyn Tray>, cx: &mut App) {
    if let Err(error) = tray.show(ICON_PNG, menu()) {
        log::error!("{error}");
        return;
    }
    tray_id(cx).set(tray.id());
    let shown = Shown {
        tray,
        view: TrayView::default(),
    };
    // `show` makes every item visible; the default view hides the
    // developer tools.
    shown.set_developer_tools(shown.view.developer_tools);
    cx.set_global(shown);
}

/// Brings the tray in line with `view`, touching only what changed.
///
/// TODO: observe `UpdateModel` (R8m) and `SettingsModel` (F6) and call
/// this from their observers; until they exist nothing calls it.
pub fn sync(view: TrayView, cx: &mut App) {
    let Some(shown) = cx.try_global::<Shown>() else {
        return;
    };
    let previous = shown.view.clone();
    if previous == view {
        return;
    }
    if previous.check_label() != view.check_label()
        && let Err(error) = shown.tray.set_label(CHECK_UPDATES, &view.check_label())
    {
        log::warn!("{error}");
    }
    if previous.developer_tools != view.developer_tools {
        shown.set_developer_tools(view.developer_tools);
    }
    cx.global_mut::<Shown>().view = view;
}

/// Runs what a tray click or menu choice asks for. Called on the main
/// thread, from the queue the platform's sink posts to.
pub fn handle(event: TrayEvent, cx: &mut App) {
    match event {
        TrayEvent::LeftClick => {
            if let Some(control) = registry::launcher_control(cx) {
                (control.toggle)(cx);
            }
        }
        TrayEvent::MenuItem { id } => match action_for(&id) {
            Some(action) => run(action, cx),
            None => log::warn!("the tray reported an unknown menu item {id}"),
        },
    }
}

fn run(action: TrayAction, cx: &mut App) {
    let request = match action {
        TrayAction::OpenLauncher => OpenRequest::Launcher,
        // TODO: `UpdateModel::check_now` before the window opens (R8m).
        TrayAction::CheckForUpdates => OpenRequest::Update,
        TrayAction::OpenSettings => OpenRequest::Settings { section: None },
        TrayAction::OpenConsole => OpenRequest::Console,
        TrayAction::Quit => return app_state::quit(cx),
    };
    // `open` logs a failure itself.
    registry::open(request, cx).ok();
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::TestAppContext;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::app_state::AppState;
    use crate::shell::registry::LauncherControl;
    use crate::shell::spec::WindowId;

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
        let fake = Fake::new();
        let tray = fake.main_thread().tray;
        cx.update(|cx| {
            register_recorders(cx);
            install(tray, cx);
        });
        fake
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
        assert_eq!(
            rows,
            [
                "Open Launcher",
                "---",
                "Check for Updates...",
                "Settings...",
                "Developer Tools...",
                "---",
                "Quit Torchsnap [CmdOrCtrl+Q]",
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
        for id in [OPEN_LAUNCHER, CHECK_UPDATES, SETTINGS, DEVELOPER_TOOLS] {
            choose(cx, id);
        }
        assert_eq!(
            opened(),
            [
                OpenRequest::Launcher,
                OpenRequest::Update,
                OpenRequest::Settings { section: None },
                OpenRequest::Console,
            ]
        );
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
}
