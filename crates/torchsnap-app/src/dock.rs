// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether Torchsnap shows in the Dock. The `showInDock` setting decides
//! the activation policy: on is a Regular app (Dock icon, Cmd+Tab entry,
//! menu bar), off is the Accessory app the launcher normally is.
//!
//! This module also owns the menus that go with it: the Dock icon's menu
//! and the menu bar. Both are built from the same facts as the tray menu
//! (`TrayView`). The menu bar takes its labels from the tray's constants.
//! The Dock menu has labels of its own, without the ellipsis.

use std::rc::Rc;
use std::time::Duration;

use gpui::{Action, App, Entity, Global, Menu, MenuItem, OsAction, SystemMenuType};
use torchsnap_core::settings::keys::{DevConsoleEnabled, ShowInDock};
use torchsnap_platform::{MainThreadPlatform, NativeWindow};
use torchsnap_ui::text::text_field;

use crate::actions;
use crate::models::settings::SettingsModel;
use crate::shell::present;
use crate::tray::{self, TrayView};

// =========================================================
// What the menus offer
// =========================================================

/// What choosing a menu entry does. Each maps onto one GPUI action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    OpenLauncher,
    ShowAbout,
    OpenSettings,
    CheckForUpdates,
    HideApp,
    HideOthers,
    ShowAll,
    Quit,
    OpenConsole,
    Minimize,
    CloseWindow,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl Command {
    fn action(self) -> Box<dyn Action> {
        match self {
            Self::OpenLauncher => Box::new(actions::OpenLauncher),
            Self::ShowAbout => Box::new(actions::ShowAbout),
            Self::OpenSettings => Box::new(actions::OpenSettings),
            Self::CheckForUpdates => Box::new(actions::CheckForUpdates),
            Self::HideApp => Box::new(actions::HideApp),
            Self::HideOthers => Box::new(actions::HideOthers),
            Self::ShowAll => Box::new(actions::ShowAll),
            Self::Quit => Box::new(actions::Quit),
            Self::OpenConsole => Box::new(actions::OpenConsole),
            Self::Minimize => Box::new(actions::Minimize),
            Self::CloseWindow => Box::new(actions::CloseWindow),
            Self::Undo => Box::new(text_field::Undo),
            Self::Redo => Box::new(text_field::Redo),
            Self::Cut => Box::new(text_field::Cut),
            Self::Copy => Box::new(text_field::Copy),
            Self::Paste => Box::new(text_field::Paste),
            Self::SelectAll => Box::new(text_field::SelectAll),
        }
    }

    /// The system's name for the editing commands, which lets the menu
    /// route them to the focused text field.
    fn os_action(self) -> Option<OsAction> {
        match self {
            Self::Undo => Some(OsAction::Undo),
            Self::Redo => Some(OsAction::Redo),
            Self::Cut => Some(OsAction::Cut),
            Self::Copy => Some(OsAction::Copy),
            Self::Paste => Some(OsAction::Paste),
            Self::SelectAll => Some(OsAction::SelectAll),
            _ => None,
        }
    }
}

/// One row of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Command {
        label: String,
        command: Command,
    },
    Separator,
    /// The system's Services submenu.
    Services,
}

fn command(label: impl Into<String>, command: Command) -> Entry {
    Entry::Command {
        label: label.into(),
        command,
    }
}

/// A menu of the menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Section {
    name: &'static str,
    entries: Vec<Entry>,
}

/// The menu bar of a Regular app. The first menu is the application menu,
/// which macOS titles with the app's name.
fn menu_bar(view: &TrayView) -> Vec<Section> {
    let mut launcher = vec![command(tray::OPEN_LAUNCHER_LABEL, Command::OpenLauncher)];
    if view.developer_tools {
        launcher.push(command(tray::DEVELOPER_TOOLS_LABEL, Command::OpenConsole));
    }
    vec![
        Section {
            name: "Torchsnap",
            entries: vec![
                command("About Torchsnap", Command::ShowAbout),
                Entry::Separator,
                command(tray::SETTINGS_LABEL, Command::OpenSettings),
                command(view.check_label(), Command::CheckForUpdates),
                Entry::Separator,
                Entry::Services,
                Entry::Separator,
                command("Hide Torchsnap", Command::HideApp),
                command("Hide Others", Command::HideOthers),
                command("Show All", Command::ShowAll),
                Entry::Separator,
                command(tray::QUIT_LABEL, Command::Quit),
            ],
        },
        Section {
            name: "Launcher",
            entries: launcher,
        },
        Section {
            name: "Edit",
            entries: vec![
                command("Undo", Command::Undo),
                command("Redo", Command::Redo),
                Entry::Separator,
                command("Cut", Command::Cut),
                command("Copy", Command::Copy),
                command("Paste", Command::Paste),
                command("Select All", Command::SelectAll),
            ],
        },
        Section {
            name: "Window",
            entries: vec![
                command("Minimize", Command::Minimize),
                command("Close Window", Command::CloseWindow),
            ],
        },
    ]
}

/// The menu of the Dock icon. The system adds Quit itself.
fn dock_menu(view: &TrayView) -> Vec<Entry> {
    let mut entries = vec![
        command("Open Launcher", Command::OpenLauncher),
        command("Settings", Command::OpenSettings),
    ];
    if view.developer_tools {
        entries.push(command("Developer Tools", Command::OpenConsole));
    }
    entries
}

fn menu_item(entry: &Entry) -> MenuItem {
    match entry {
        Entry::Separator => MenuItem::separator(),
        Entry::Services => MenuItem::os_submenu("Services", SystemMenuType::Services),
        Entry::Command { label, command } => MenuItem::Action {
            name: label.clone().into(),
            action: command.action(),
            os_action: command.os_action(),
            checked: false,
            disabled: false,
        },
    }
}

fn menu_items(entries: &[Entry]) -> Vec<MenuItem> {
    entries.iter().map(menu_item).collect()
}

fn menus(sections: &[Section]) -> Vec<Menu> {
    sections
        .iter()
        .map(|section| Menu::new(section.name).items(menu_items(&section.entries)))
        .collect()
}

// =========================================================
// State
// =========================================================

/// What the app asked the platform for. The start-up phase of
/// `platform::init` reads `shown` when it ends, so a phase that ran into a
/// switched-on Dock does not drop the app back to Accessory.
struct DockState {
    shown: bool,
    /// The General page turned the switch on and the change has not
    /// reached [`follow`] yet. Only such a change activates the app: one
    /// that arrives from a reload of `settings.json` must not take the
    /// focus.
    user_turned_on: bool,
    /// The menu bar as last set. GPUI keeps every action of every menu it
    /// was given, so a menu is set again only when it differs.
    menu_bar: Vec<Section>,
    dock_menu: Vec<Entry>,
}

impl Global for DockState {}

/// Whether the app is in the Dock: the value of the setting the policy
/// follows. `false` before [`init`] ran.
pub fn shown(cx: &App) -> bool {
    cx.try_global::<DockState>()
        .is_some_and(|state| state.shown)
}

/// Whether the menu actions that only a Regular app has (Hide, Hide
/// Others, Show All) act. Their keys stay bound while the app is an
/// Accessory app, and then do nothing.
pub fn menu_actions_enabled(cx: &App) -> bool {
    shown(cx)
}

// =========================================================
// Following the setting
// =========================================================

/// How long [`reactivate`] keeps the app deactivated: one timer tick.
const REACTIVATE_AFTER: Duration = Duration::from_millis(1);

/// Sets "Show in Dock" the way the General page does: a switch the user
/// turns on also activates the app (see [`follow`]).
pub fn choose_show_in_dock(settings: &Entity<SettingsModel>, on: bool, cx: &mut App) {
    // The observers run when this update's effects flush, so the flag is
    // set before [`follow`] reads it.
    if on && cx.has_global::<DockState>() {
        cx.global_mut::<DockState>().user_turned_on = true;
    }
    settings.update(cx, |settings, cx| settings.set::<ShowInDock>(on, cx));
}

/// Applies the setting and follows it. Without the models or the
/// main-thread platform the app stays Accessory.
pub fn init(cx: &mut App) {
    let Some(platform) = MainThreadPlatform::current() else {
        log::error!("the Dock setting cannot be followed: no main-thread platform");
        return;
    };
    let Some(settings) = tray::settings_model(cx) else {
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
    cx.set_global(DockState {
        shown: wanted,
        user_turned_on: false,
        menu_bar: Vec::new(),
        dock_menu: Vec::new(),
    });
    if wanted {
        window.set_regular_activation(true);
    }
    sync_menus(&settings, cx);
    // A start that finds the app active (opened from Finder, say) needs the
    // same nudge as a switch turned on, to get its menu bar. A start that
    // finds it inactive must not take the focus.
    if wanted && window.app_is_active() {
        reactivate(&*window, cx);
    }
    cx.observe(&settings, {
        let settings = settings.clone();
        move |_, cx| follow(&*window, &settings, cx)
    })
    .detach();
    // The update model exists once the feature models started, which is
    // before this step. Without it "Check for Updates..." keeps its plain
    // label.
    if let Some(update) = crate::update::try_model(cx) {
        cx.observe(&update, move |_, cx| sync_menus(&settings, cx))
            .detach();
    }
}

/// Brings the policy and the menus in line with the settings after any
/// change of the settings model; a change of another key finds both as
/// they were.
fn follow(window: &dyn NativeWindow, settings: &Entity<SettingsModel>, cx: &mut App) {
    let wanted = settings.read(cx).get::<ShowInDock>();
    if !cx.has_global::<DockState>() {
        return;
    }
    // A flag that no change used up (the switch was on already) must not
    // reach a later one.
    let chosen = std::mem::take(&mut cx.global_mut::<DockState>().user_turned_on);
    let changed = cx.global::<DockState>().shown != wanted;
    if changed {
        cx.global_mut::<DockState>().shown = wanted;
        window.set_regular_activation(wanted);
    }
    // The menu bar goes in between: the policy first, so there is a menu
    // bar to fill, and the activation last, so the system shows it.
    sync_menus(settings, cx);
    if changed && wanted && chosen {
        reactivate(window, cx);
    }
}

/// Gives an app that became Regular its menu bar. GPUI documents that such
/// an app needs an activation before its menu bar appears, and activating
/// an app that is active already may do nothing. So an active app gives up
/// its active state and takes it again one timer tick later, in another
/// turn of the run loop. That the menu bar then appears is a manual check:
/// the test platform has no system menu bar.
fn reactivate(window: &dyn NativeWindow, cx: &mut App) {
    if window.app_is_active() {
        window.deactivate_app();
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REACTIVATE_AFTER).await;
        cx.update(|cx| {
            note(cx, "activate");
            present::activate_app(cx);
        });
    })
    .detach();
}

/// The facts the menus show, read from the models themselves so they are
/// right at start and need no tray.
fn view_from_models(settings: &Entity<SettingsModel>, cx: &App) -> TrayView {
    TrayView {
        waiting_update: crate::update::try_model(cx)
            .and_then(|model| tray::waiting_update(model.read(cx).phase())),
        developer_tools: settings.read(cx).get::<DevConsoleEnabled>(),
    }
}

/// Sets the menu bar and the Dock menu to what the models call for. The
/// menu bar exists only while the app shows in the Dock; an Accessory
/// app has none.
fn sync_menus(settings: &Entity<SettingsModel>, cx: &mut App) {
    let view = view_from_models(settings, cx);
    let Some(state) = cx.try_global::<DockState>() else {
        return;
    };
    let wanted_bar = if state.shown {
        menu_bar(&view)
    } else {
        Vec::new()
    };
    let wanted_dock = dock_menu(&view);
    let bar_changed = wanted_bar != state.menu_bar;
    let dock_changed = wanted_dock != state.dock_menu;
    if bar_changed {
        cx.set_menus(menus(&wanted_bar));
        note(cx, "set_menus");
    }
    if dock_changed {
        set_dock_menu(menu_items(&wanted_dock), cx);
    }
    let state = cx.global_mut::<DockState>();
    state.menu_bar = wanted_bar;
    state.dock_menu = wanted_dock;
}

/// The order in which a test saw the app's calls, as far as `dock.rs`
/// makes them itself.
#[cfg(test)]
pub(crate) struct DockEvents(pub Rc<std::cell::RefCell<Vec<String>>>);

#[cfg(test)]
impl Global for DockEvents {}

#[cfg(test)]
fn note(cx: &App, event: &str) {
    if let Some(events) = cx.try_global::<DockEvents>() {
        events.0.borrow_mut().push(event.to_owned());
    }
}

#[cfg(not(test))]
fn note(_: &App, _: &str) {}

#[cfg(not(test))]
fn set_dock_menu(items: Vec<MenuItem>, cx: &App) {
    cx.set_dock_menu(items);
}

/// GPUI's test platform drops the Dock menu, so a test reads it from the
/// recorder it installs.
#[cfg(test)]
pub(crate) struct DockMenuRecorder(pub Rc<std::cell::RefCell<Vec<Vec<MenuItem>>>>);

#[cfg(test)]
impl Global for DockMenuRecorder {}

#[cfg(test)]
fn set_dock_menu(items: Vec<MenuItem>, cx: &App) {
    match cx.try_global::<DockMenuRecorder>() {
        Some(recorder) => recorder.0.borrow_mut().push(items),
        None => cx.set_dock_menu(items),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;

    use gpui::{AppContext as _, OwnedMenuItem, TestAppContext};
    use serde_json::json;
    use torchsnap_core::updates::state::{Available, Phase};
    use torchsnap_platform::fake::Fake;
    use torchsnap_platform::{PlatformResult, RawWindowHandle, Rect, Screen};

    use super::*;
    use crate::app_state::{AppState, Models};
    use crate::bridge::call::BlockingPool;
    use crate::models::launcher_session::LauncherSession;
    use crate::ports::update::UpdatePort;
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::update::FakeUpdate;

    const REGULAR: &str = "NativeWindow::set_regular_activation true";
    const ACCESSORY: &str = "NativeWindow::set_regular_activation false";

    /// The Dock menus the follower set, as the labels and action names the
    /// system would show.
    type DockMenus = Rc<RefCell<Vec<Vec<MenuItem>>>>;

    /// The Dock follower started over a settings model that holds `stored`.
    fn started(
        stored: &[(&'static str, serde_json::Value)],
        cx: &mut TestAppContext,
    ) -> (Fake, Entity<SettingsModel>, DockMenus) {
        let fake = Fake::new();
        let window = fake.main_thread().window;
        let stored = stored.to_vec();
        let recorded = DockMenus::default();
        let settings = cx.update(|cx| {
            cx.set_global(DockMenuRecorder(recorded.clone()));
            let settings = settings_model(FakeSettings::new(stored), cx);
            start(window, settings.clone(), cx);
            settings
        });
        (fake, settings, recorded)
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
            cx.set_global(DockEvents(log));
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
            crate::update::init_with(port, settings, BlockingPool::TestExecutor, |_| {}, cx);
        });
        fake
    }

    // =====================================================
    // The activation policy
    // =====================================================

    #[gpui::test]
    fn the_switch_on_at_start_makes_the_app_regular(cx: &mut TestAppContext) {
        let (fake, _, _) = started(&[("showInDock", json!(true))], cx);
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
        let before = present::activations();
        let _ = started(&[("showInDock", json!(true))], cx);
        assert_eq!(present::activations(), before);
    }

    #[gpui::test]
    fn turning_the_switch_on_applies_at_once_and_activates_the_app(cx: &mut TestAppContext) {
        let (fake, settings, _) = started(&[], cx);
        let before = present::activations();

        choose_in_dock(&settings, true, cx);
        cx.executor().advance_clock(REACTIVATE_AFTER);

        assert_eq!(fake.calls(), [REGULAR]);
        assert!(cx.update(|cx| shown(cx)));
        assert_eq!(
            present::activations(),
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

        cx.executor().advance_clock(REACTIVATE_AFTER);
        assert_eq!(
            logged(&events),
            ["regular true", "set_menus", "deactivate", "activate"]
        );
    }

    #[gpui::test]
    fn an_inactive_app_is_activated_without_a_deactivation(cx: &mut TestAppContext) {
        let (settings, events) = started_ordered(&[], false, cx);

        choose_in_dock(&settings, true, cx);
        cx.executor().advance_clock(REACTIVATE_AFTER);

        assert_eq!(logged(&events), ["regular true", "set_menus", "activate"]);
    }

    #[gpui::test]
    fn a_reloaded_switch_sets_the_menu_bar_and_nothing_more(cx: &mut TestAppContext) {
        let (settings, events) = started_ordered(&[], true, cx);

        reload_show_in_dock(&settings, true, cx);
        cx.executor().advance_clock(REACTIVATE_AFTER);

        assert_eq!(logged(&events), ["regular true", "set_menus"]);
    }

    #[gpui::test]
    fn a_start_with_the_switch_on_bounces_an_active_app(cx: &mut TestAppContext) {
        let (_, events) = started_ordered(&[("showInDock", json!(true))], true, cx);
        assert_eq!(logged(&events), ["regular true", "set_menus", "deactivate"]);

        cx.executor().advance_clock(REACTIVATE_AFTER);
        assert_eq!(
            logged(&events),
            ["regular true", "set_menus", "deactivate", "activate"]
        );
    }

    #[gpui::test]
    fn a_start_with_the_switch_on_leaves_an_inactive_app_alone(cx: &mut TestAppContext) {
        let (_, events) = started_ordered(&[("showInDock", json!(true))], false, cx);
        cx.executor().advance_clock(REACTIVATE_AFTER);
        assert_eq!(logged(&events), ["regular true", "set_menus"]);
    }

    #[gpui::test]
    fn turning_the_switch_off_drops_the_menu_bar_after_the_policy(cx: &mut TestAppContext) {
        let (settings, events) = started_ordered(&[("showInDock", json!(true))], false, cx);
        events.borrow_mut().clear();

        choose_in_dock(&settings, false, cx);

        assert_eq!(logged(&events), ["regular false", "set_menus"]);
        assert!(bar(cx).is_empty());
    }

    #[gpui::test]
    fn a_reloaded_switch_changes_the_policy_without_activating(cx: &mut TestAppContext) {
        let (fake, settings, _) = started(&[], cx);
        let before = present::activations();

        reload_show_in_dock(&settings, true, cx);

        assert_eq!(fake.calls(), [REGULAR]);
        assert_eq!(
            present::activations(),
            before,
            "an edit of settings.json from outside must not take the focus"
        );
    }

    #[gpui::test]
    fn a_reload_after_a_choice_does_not_activate(cx: &mut TestAppContext) {
        let (_, settings, _) = started(&[], cx);
        choose_in_dock(&settings, true, cx);
        choose_in_dock(&settings, false, cx);
        let before = present::activations();

        reload_show_in_dock(&settings, true, cx);

        assert_eq!(present::activations(), before);
    }

    #[gpui::test]
    fn turning_the_switch_off_applies_at_once_without_activating(cx: &mut TestAppContext) {
        let (fake, settings, _) = started(&[("showInDock", json!(true))], cx);
        let before = present::activations();

        set_show_in_dock(&settings, false, cx);

        assert_eq!(fake.calls(), [REGULAR, ACCESSORY]);
        assert!(!cx.update(|cx| shown(cx)));
        assert_eq!(present::activations(), before);
    }

    #[gpui::test]
    fn another_setting_changing_makes_no_platform_call(cx: &mut TestAppContext) {
        let (fake, settings, _) = started(&[("showInDock", json!(true))], cx);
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

    #[gpui::test]
    fn init_follows_the_settings_model_of_the_app_state(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.main_thread().install();
        cx.update(|cx| {
            let settings = settings_model(FakeSettings::new([("showInDock", json!(true))]), cx);
            let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let mut state = AppState::new(torchsnap_platform::Platform::unsupported());
            state.models = Some(Models {
                settings,
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
            init(cx);
        });
        assert_eq!(fake.calls(), [REGULAR]);
        assert!(cx.update(|cx| shown(cx)));
    }

    #[gpui::test]
    fn the_hide_actions_leave_the_platform_alone_while_the_app_is_accessory(
        cx: &mut TestAppContext,
    ) {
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
        let _ = started(&[("showInDock", json!(true))], cx);
        assert_eq!(menu_names(cx), ["Torchsnap", "Launcher", "Edit", "Window"]);
    }

    #[gpui::test]
    fn the_application_menu_has_the_usual_items_in_order(cx: &mut TestAppContext) {
        let _ = started(&[("showInDock", json!(true))], cx);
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
        let _ = started(&[("showInDock", json!(true))], cx);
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
    fn developer_tools_are_in_the_launcher_menu_only_while_the_console_is_on(
        cx: &mut TestAppContext,
    ) {
        let (_, settings, _) = started(&[("showInDock", json!(true))], cx);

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
        let _ = started(&[("showInDock", json!(true))], cx);
        assert!(
            bar(cx)[0].contains("Update to 0.17.0... [app::CheckForUpdates]"),
            "{}",
            bar(cx)[0]
        );
    }

    #[gpui::test]
    fn a_waiting_update_relabels_and_its_end_restores_the_menu_item(cx: &mut TestAppContext) {
        let update = update_model(Phase::Idle, cx);
        let (_, _, dock) = started(&[("showInDock", json!(true))], cx);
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
        let (_, settings, dock) = started(&[("showInDock", json!(true))], cx);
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
        let (_, settings, dock) = started(&[("devConsole.enabled", json!(true))], cx);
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
        let (_, settings, dock) = started(&[("showInDock", json!(true))], cx);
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
}
