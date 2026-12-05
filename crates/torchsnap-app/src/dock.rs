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
#[path = "dock_tests.rs"]
mod tests;
