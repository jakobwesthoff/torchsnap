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
use torchsnap_base::error::Chain;

use gpui::{App, Entity, Global};
use torchsnap_base::settings::keys::DevConsoleEnabled;
use torchsnap_platform::{MainThreadPlatform, Tray, TrayEvent, TrayMenuItem};
use torchsnap_ui::keys::host_os;
use torchsnap_updates::state::Phase;

use crate::app::app_state::{self, AppState};
use crate::app::keymap;
use crate::models::settings::SettingsModel;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

/// The template icon, tinted by the menu bar (`just asset-tray-icon`).
const ICON_PNG: &[u8] = include_bytes!("../../../../assets/tray-icon/tray-icon-template.png");

/// The label "Check for Updates..." has while no update waits.
const CHECK_LABEL: &str = "Check for Updates...";

/// The labels the tray, the menu bar and the Dock menu have in common.
pub(crate) const OPEN_LAUNCHER_LABEL: &str = "Open Launcher";
pub(crate) const SETTINGS_LABEL: &str = "Settings...";
pub(crate) const DEVELOPER_TOOLS_LABEL: &str = "Developer Tools...";
pub(crate) const QUIT_LABEL: &str = "Quit Torchsnap";

const OPEN_LAUNCHER: &str = "open-launcher";
const CHECK_UPDATES: &str = "check-updates";
const SETTINGS: &str = "settings";
const DEVELOPER_TOOLS: &str = "developer-tools";
const QUIT: &str = "quit";

/// Every item of the menu.
const ALL_ITEMS: [&str; 5] = [
    OPEN_LAUNCHER,
    CHECK_UPDATES,
    SETTINGS,
    DEVELOPER_TOOLS,
    QUIT,
];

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
    /// `dev_console.enabled`. "Developer Tools..." shows only while on.
    pub developer_tools: bool,
}

impl TrayView {
    /// The facts as the models have them, so they are right at start and
    /// need no tray. A model that does not exist yet counts as off.
    pub(crate) fn of(settings: Option<&Entity<SettingsModel>>, cx: &App) -> Self {
        Self {
            waiting_update: crate::app::update::try_model(cx)
                .and_then(|model| waiting_update(model.read(cx).phase())),
            developer_tools: settings
                .is_some_and(|settings| settings.read(cx).get::<DevConsoleEnabled>()),
        }
    }

    pub(crate) fn check_label(&self) -> String {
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
    // The label is drawn from the key that is bound, so the menu cannot
    // show a key the keymap does not have; on a system without a Quit key
    // the item shows none.
    let quit_accelerator = keymap::app_keys()
        .key_of::<crate::app::actions::Quit>(host_os())
        .map(keymap::accelerator);
    vec![
        item(OPEN_LAUNCHER, OPEN_LAUNCHER_LABEL, None),
        TrayMenuItem::Separator,
        item(CHECK_UPDATES, CHECK_LABEL, None),
        item(SETTINGS, SETTINGS_LABEL, None),
        item(DEVELOPER_TOOLS, DEVELOPER_TOOLS_LABEL, None),
        TrayMenuItem::Separator,
        item(QUIT, QUIT_LABEL, quit_accelerator.as_deref()),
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
    /// Set by [`deactivate`]: the menu is empty and nothing the tray reports
    /// does anything.
    deactivated: bool,
}

impl Global for Shown {}

impl Shown {
    fn set_developer_tools(&self, visible: bool) {
        if let Err(error) = self.tray.set_visible(DEVELOPER_TOOLS, visible) {
            log::warn!(reason:% = Chain(&error); "Could not show or hide Developer Tools in the tray menu: {}", Chain(&error));
        }
    }
}

/// Shows the tray on the main thread's platform, with the menu for the
/// view the settings give.
pub fn init(cx: &mut App) {
    match MainThreadPlatform::current() {
        Some(platform) => install(platform.tray, cx),
        None => log::error!("Could not start the tray: there is no main-thread platform"),
    }
}

pub(crate) fn install(tray: Rc<dyn Tray>, cx: &mut App) {
    if let Err(error) = tray.show(ICON_PNG, menu()) {
        log::error!(reason:% = Chain(&error); "Could not show the tray: {}", Chain(&error));
        return;
    }
    tray_id(cx).set(tray.id());
    cx.set_global(Shown {
        tray,
        // `show` makes every item visible with the labels of `menu`. The
        // view starts as that, so the first `sync` changes what differs.
        view: TrayView {
            developer_tools: true,
            waiting_update: None,
        },
        deactivated: false,
    });
    if let Some(settings) = settings_model(cx) {
        observe_settings(&settings, cx);
    }
    observe_update(cx);
    sync_with_models(cx);
}

/// The settings model, absent before the app's models exist.
pub(crate) fn settings_model(cx: &App) -> Option<Entity<SettingsModel>> {
    cx.try_global::<AppState>()?
        .models
        .as_ref()
        .map(|models| models.settings.clone())
}

/// Brings the tray in line with what the models say now.
fn sync_with_models(cx: &mut App) {
    let view = TrayView::of(settings_model(cx).as_ref(), cx);
    sync(view, cx);
}

/// Shows or hides "Developer Tools..." as `dev_console.enabled` changes.
/// Every change of the model arrives here, and `sync` drops the ones that
/// leave the view as it was.
fn observe_settings(settings: &Entity<SettingsModel>, cx: &mut App) {
    cx.observe(settings, |_, cx| sync_with_models(cx)).detach();
}

/// Relabels "Check for Updates..." as the update model's phase changes,
/// and once for the phase it has now. Without a model there is nothing to
/// follow.
pub fn observe_update(cx: &mut App) {
    let Some(model) = crate::app::update::try_model(cx) else {
        return;
    };
    sync_with_models(cx);
    cx.observe(&model, |_, cx| sync_with_models(cx)).detach();
}

/// The version of the update that waits in `phase`, which relabels
/// "Check for Updates...".
fn waiting_update(phase: &Phase) -> Option<String> {
    match phase {
        Phase::Available(available) => Some(available.version.clone()),
        _ => None,
    }
}

/// Brings the tray in line with `view`, touching only what changed.
pub fn sync(view: TrayView, cx: &mut App) {
    let Some(shown) = cx.try_global::<Shown>() else {
        return;
    };
    if shown.deactivated {
        return;
    }
    let previous = shown.view.clone();
    if previous == view {
        return;
    }
    if previous.check_label() != view.check_label()
        && let Err(error) = shown.tray.set_label(CHECK_UPDATES, &view.check_label())
    {
        log::warn!(reason:% = Chain(&error); "Could not relabel the update item of the tray menu: {}", Chain(&error));
    }
    if previous.developer_tools != view.developer_tools {
        shown.set_developer_tools(view.developer_tools);
    }
    cx.global_mut::<Shown>().view = view;
}

/// Leaves the icon where it is and makes the tray do nothing: every menu item
/// is hidden, so the menu has nothing to choose, and a click on the icon is
/// ignored. The quit does this before it waits for the gadgets. The icon
/// goes with the process, not before: showing the tray anew would give the
/// status item a new id and a new place in the menu bar.
pub fn deactivate(cx: &mut App) {
    let Some(shown) = cx.try_global::<Shown>() else {
        return;
    };
    for id in ALL_ITEMS {
        if let Err(error) = shown.tray.set_visible(id, false) {
            log::warn!(reason:% = Chain(&error); "Could not hide an item of the tray menu: {}", Chain(&error));
        }
    }
    cx.global_mut::<Shown>().deactivated = true;
}

/// Runs what a tray click or menu choice asks for. Called on the main
/// thread, from the queue the platform's sink posts to.
pub fn handle(event: TrayEvent, cx: &mut App) {
    if cx
        .try_global::<Shown>()
        .is_some_and(|shown| shown.deactivated)
    {
        return;
    }
    match event {
        TrayEvent::LeftClick => {
            if let Some(control) = registry::launcher_control(cx) {
                (control.toggle)(cx);
            }
        }
        TrayEvent::MenuItem { id } => match action_for(&id) {
            Some(action) => run(action, cx),
            None => log::warn!(item:% = id; "Ignored an unknown menu item of the tray: {id}"),
        },
    }
}

fn run(action: TrayAction, cx: &mut App) {
    let request = match action {
        TrayAction::OpenLauncher => OpenRequest::Launcher,
        TrayAction::CheckForUpdates => return crate::app::update::check_for_updates(cx),
        TrayAction::OpenSettings => OpenRequest::Settings { section: None },
        TrayAction::OpenConsole => OpenRequest::Console,
        TrayAction::Quit => return app_state::quit(cx),
    };
    // `open` logs a failure itself.
    torchsnap_base::best_effort::discard(registry::open(request, cx), "open logs its own failure");
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;
